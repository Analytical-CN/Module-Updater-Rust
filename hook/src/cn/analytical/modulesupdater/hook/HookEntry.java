package cn.analytical.modulesupdater.hook;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;

import java.io.BufferedReader;
import java.io.File;
import java.io.InputStreamReader;
import java.lang.ref.WeakReference;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.SocketAddress;
import java.net.URL;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;

import javax.net.ssl.SSLSocketFactory;

import de.robv.android.xposed.IXposedHookLoadPackage;
import de.robv.android.xposed.XC_MethodHook;
import de.robv.android.xposed.XposedBridge;
import de.robv.android.xposed.callbacks.XC_LoadPackage;

/**
 * Module Updater 可选的 LSPosed 事件触发模块（极小实现）。
 *
 * 思路：不定位任何管理器内部类，只在管理器进程里观察网络请求。
 * 管理器检查模块更新时必然请求各模块 module.prop 的 updateJson，
 * 命中本地 updateJson 地址后即通过 root 直接调用主模块 scripts/mu（Rust 主程序），
 * 由主模块按 options.conf 的四段式选项（关闭 / 仅检查 / 弹窗询问 / 自动安装）决定对应动作。
 *
 * 备注：不常驻额外进程；LSPosed 卸载本 APK 后即完全失效。
 */
public class HookEntry implements IXposedHookLoadPackage {
    private static final String TAG = "ModulesUpdaterHook";
    private static final String SELF_PKG = "cn.analytical.modulesupdater.hook";
    private static final String SCRIPT = "/data/adb/modules/adaptive_module_hub/scripts/mu";
    private static final String CMD_PREFIX = "'" + SCRIPT + "' hook ";
    private static final long DEBOUNCE_MS = 12000L;

    private static final AtomicBoolean STARTED = new AtomicBoolean(false);
    private static final AtomicLong LAST_TRIGGER = new AtomicLong(0);
    private static final AtomicBoolean DIALOG_SHOWING = new AtomicBoolean(false);

    private static volatile Set<String> updateUrls = Collections.emptySet();
    private static volatile Set<String> updateHosts = Collections.emptySet();
    private static volatile boolean urlsLoaded = false;
    /** DNS 解析时记录的 IP -> 模块 updateJson 域名；端口连接得到 IP 时反查用。 */
    private static final Map<String, String> ipToHost = new ConcurrentHashMap<String, String>();
    /** 多个 updateJson 域名共用同一 IP 时不凭 IP 猜测，避免误触发（如 github.com 与 api.github.com）。 */
    private static final Set<String> ambiguousIps = Collections.newSetFromMap(
            new ConcurrentHashMap<String, Boolean>());

    private static volatile WeakReference<Activity> resumedActivity = new WeakReference<Activity>(null);
    private static volatile boolean resumed = false;
    private static volatile Method requestUrlMethod;
    private static volatile Field requestUrlField;

    @Override
    public void handleLoadPackage(XC_LoadPackage.LoadPackageParam lpparam) throws Throwable {
        if (lpparam == null || lpparam.packageName == null) return;
        // 不碰系统进程和自身；其余包名由 LSPosed 作用域控制（兼容改包名/新分支）
        if ("android".equals(lpparam.packageName) || SELF_PKG.equals(lpparam.packageName)) return;
        if (!STARTED.compareAndSet(false, true)) return;

        try {
            hookActivityResume();
        } catch (Throwable t) {
            Log.w(TAG, "activity lifecycle hook failed", t);
        }
        try {
            hookUrlConnection();
        } catch (Throwable t) {
            Log.w(TAG, "URLConnection hook failed", t);
        }
        try {
            hookOkHttp(lpparam.classLoader);
        } catch (Throwable t) {
            Log.w(TAG, "OkHttp hook failed", t);
        }
        try {
            hookHostResolution();
        } catch (Throwable t) {
            Log.w(TAG, "host resolution hook failed", t);
        }
        try {
            hookSocketConnect();
        } catch (Throwable t) {
            Log.w(TAG, "socket hook failed", t);
        }
        try {
            hookSslSocketFactory();
        } catch (Throwable t) {
            Log.w(TAG, "SSL factory hook failed", t);
        }

        Log.i(TAG, "loaded in " + lpparam.packageName + " pid=" + android.os.Process.myPid());
        loadUrlsAsync();
    }

    /* ---------- Activity 上下文（仅用于弹窗，不参与触发判定） ---------- */

    private static void hookActivityResume() {
        XposedBridge.hookAllMethods(Activity.class, "onResume", new XC_MethodHook() {
            @Override
            protected void afterHookedMethod(MethodHookParam param) {
                if (param.thisObject instanceof Activity) {
                    resumedActivity = new WeakReference<Activity>((Activity) param.thisObject);
                    resumed = true;
                }
            }
        });
        XposedBridge.hookAllMethods(Activity.class, "onPause", new XC_MethodHook() {
            @Override
            protected void beforeHookedMethod(MethodHookParam param) {
                if (param.thisObject instanceof Activity) {
                    Activity cur = resumedActivity.get();
                    if (cur == null || cur == param.thisObject) resumed = false;
                }
            }
        });
    }

    /* ---------- 网络请求观测：OkHttp + HttpURLConnection ---------- */

    private static void hookOkHttp(ClassLoader cl) {
        final Class<?> builder;
        try {
            builder = Class.forName("okhttp3.Request$Builder", false, cl);
        } catch (Throwable t) {
            return; // 管理器不用 OkHttp 或已被混淆，依赖 URL.openConnection / 其它分支
        }
        XposedBridge.hookAllMethods(builder, "url", new XC_MethodHook() {
            @Override
            protected void beforeHookedMethod(MethodHookParam param) {
                try {
                    if (param.args != null && param.args.length == 1 && param.args[0] instanceof String) {
                        onRequestUrl((String) param.args[0]);
                    }
                } catch (Throwable ignored) {
                }
            }
        });
        XposedBridge.hookAllMethods(builder, "build", new XC_MethodHook() {
            @Override
            protected void afterHookedMethod(MethodHookParam param) {
                if (param.getThrowable() != null) return;
                try {
                    Object req = param.getResult();
                    if (req == null) return;
                    Object httpUrl = null;
                    Method m = requestUrlMethod;
                    if (m == null) {
                        try {
                            m = req.getClass().getMethod("url");
                            requestUrlMethod = m;
                        } catch (Throwable ignored) {
                            m = null;
                        }
                    }
                    if (m != null) {
                        try {
                            httpUrl = m.invoke(req);
                        } catch (Throwable ignored) {
                            httpUrl = null;
                        }
                    }
                    if (httpUrl == null) {
                        Field f = requestUrlField;
                        if (f == null) {
                            try {
                                f = req.getClass().getDeclaredField("url");
                                f.setAccessible(true);
                                requestUrlField = f;
                            } catch (Throwable ignored) {
                                f = null;
                            }
                        }
                        if (f != null) {
                            try {
                                httpUrl = f.get(req);
                            } catch (Throwable ignored) {
                                httpUrl = null;
                            }
                        }
                    }
                    if (httpUrl != null) onRequestUrl(String.valueOf(httpUrl));
                } catch (Throwable ignored) {
                }
            }
        });
    }

    private static void hookUrlConnection() {
        XposedBridge.hookAllMethods(URL.class, "openConnection", new XC_MethodHook() {
            @Override
            protected void beforeHookedMethod(MethodHookParam param) {
                if (param.thisObject instanceof URL) {
                    onRequestUrl(String.valueOf(param.thisObject));
                }
            }
        });
    }

    /* ---------- 通用网络层触发（应对管理器把 OkHttp 类名整体混淆） ---------- */

    /** 解析域名时命中 updateJson 域名即触发，并记录 IP 供后续端口连接反查。 */
    private static void hookHostResolution() {
        XposedBridge.hookAllMethods(InetAddress.class, "getAllByName", new XC_MethodHook() {
            @Override
            protected void afterHookedMethod(MethodHookParam param) {
                if (param.getThrowable() != null || !urlsLoaded) return;
                try {
                    if (param.args == null || param.args.length < 1 || !(param.args[0] instanceof String)) return;
                    Object res = param.getResult();
                    if (!(res instanceof InetAddress[])) return;
                    noteHost((String) param.args[0], (InetAddress[]) res);
                } catch (Throwable ignored) {
                }
            }
        });
        XposedBridge.hookAllMethods(InetAddress.class, "getByName", new XC_MethodHook() {
            @Override
            protected void afterHookedMethod(MethodHookParam param) {
                if (param.getThrowable() != null || !urlsLoaded) return;
                try {
                    if (param.args == null || param.args.length < 1 || !(param.args[0] instanceof String)) return;
                    Object res = param.getResult();
                    if (res instanceof InetAddress) {
                        noteHost((String) param.args[0], new InetAddress[]{(InetAddress) res});
                    }
                } catch (Throwable ignored) {
                }
            }
        });
    }

    private static void noteHost(String rawHost, InetAddress[] addrs) {
        String host = normalizeHost(rawHost);
        if (host == null || !updateHosts.contains(host)) return;
        if (addrs != null) {
            for (int i = 0; i < addrs.length; i++) {
                InetAddress a = addrs[i];
                if (a == null) continue;
                String ip = a.getHostAddress();
                if (ip == null || ip.length() == 0) continue;
                String prev = ipToHost.putIfAbsent(ip, host);
                if (prev != null && !prev.equals(host)) ambiguousIps.add(ip);
            }
        }
        trigger();
    }

    /** 连接任意地址前检查目标域名/IP 是否属于模块 updateJson。 */
    private static void hookSocketConnect() {
        XC_MethodHook cb = new XC_MethodHook() {
            @Override
            protected void beforeHookedMethod(MethodHookParam param) {
                if (!urlsLoaded) return;
                try {
                    if (param.args != null && param.args.length > 0 && param.args[0] instanceof SocketAddress) {
                        checkAddress((SocketAddress) param.args[0]);
                    }
                } catch (Throwable ignored) {
                }
            }
        };
        XposedBridge.hookAllMethods(Socket.class, "connect", cb);
        // Conscrypt 的 SSLSocket 实现（AbstractConscryptSocket 等）覆盖了 connect，需单独补挂
        hookDeclaredConnect("com.android.org.conscrypt.AbstractConscryptSocket", cb);
        hookDeclaredConnect("com.android.org.conscrypt.ConscryptFileDescriptorSocket", cb);
        hookDeclaredConnect("com.android.org.conscrypt.ConscryptEngineSocket", cb);
        hookDeclaredConnect("com.android.org.conscrypt.OpenSSLSocketImpl", cb);
        hookDeclaredConnect("com.android.org.conscrypt.SSLSocketImpl", cb);
    }

    private static void hookDeclaredConnect(String className, XC_MethodHook cb) {
        try {
            Class<?> c = Class.forName(className, false, HookEntry.class.getClassLoader());
            XposedBridge.hookAllMethods(c, "connect", cb);
        } catch (Throwable ignored) {
        }
    }

    private static void checkAddress(SocketAddress sa) {
        if (!(sa instanceof InetSocketAddress)) return;
        InetSocketAddress isa = (InetSocketAddress) sa;
        String h = normalizeHost(isa.getHostString());
        if (h != null && updateHosts.contains(h)) {
            trigger();
            return;
        }
        InetAddress a = isa.getAddress();
        if (a != null) {
            String ip = a.getHostAddress();
            if (ip != null && !ambiguousIps.contains(ip)) {
                String mapped = ipToHost.get(ip);
                if (mapped != null && updateHosts.contains(mapped)) trigger();
            }
        }
    }

    /** TLS 建连时 createSocket(socket, host, port, autoClose) 的 host 参数是明文域名。 */
    private static void hookSslSocketFactory() {
        XC_MethodHook cb = new XC_MethodHook() {
            @Override
            protected void beforeHookedMethod(MethodHookParam param) {
                if (!urlsLoaded) return;
                try {
                    Object[] a = param.args;
                    if (a != null && a.length == 4 && a[0] instanceof Socket && a[1] instanceof String) {
                        String h = normalizeHost((String) a[1]);
                        if (h != null && updateHosts.contains(h)) trigger();
                    }
                } catch (Throwable ignored) {
                }
            }
        };
        try {
            XposedBridge.hookAllMethods(SSLSocketFactory.class, "createSocket", cb);
        } catch (Throwable ignored) {
        }
        // Android 平台自带的 Conscrypt 实现类可能覆盖 createSocket，补挂（类不存在就跳过）
        hookDeclaredCreateSocket("com.android.org.conscrypt.OpenSSLSocketFactoryImpl", cb);
        hookDeclaredCreateSocket("com.android.org.conscrypt.ConscryptSSLSocketFactory", cb);
        hookDeclaredCreateSocket("com.android.org.conscrypt.SSLSocketFactoryImpl", cb);
        hookDeclaredCreateSocket("org.conscrypt.OpenSSLSocketFactoryImpl", cb);
        hookDeclaredCreateSocket("org.conscrypt.ConscryptSSLSocketFactory", cb);
    }

    private static void hookDeclaredCreateSocket(String className, XC_MethodHook cb) {
        try {
            Class<?> c = Class.forName(className, false, HookEntry.class.getClassLoader());
            XposedBridge.hookAllMethods(c, "createSocket", cb);
        } catch (Throwable ignored) {
        }
    }

    private static String normalizeHost(String raw) {
        return HookRules.normalizeHost(raw);
    }

    private static String hostOfUrl(String url) {
        return HookRules.hostOfUrl(url);
    }

    private static void onRequestUrl(String raw) {
        if (raw == null) return;
        String url = raw.trim();
        if (url.length() < 10) return;
        String lower = url.toLowerCase(Locale.ROOT);
        if (!lower.startsWith("http://") && !lower.startsWith("https://")) return;

        boolean hit = updateUrls.contains(url);
        if (!hit && !urlsLoaded) hit = HookRules.isUpdateLike(lower);
        if (hit) trigger();
    }

    /* ---------- 触发与脚本执行 ---------- */

    private static void trigger() {
        long now = SystemClock.elapsedRealtime();
        while (true) {
            long last = LAST_TRIGGER.get();
            if (last != 0 && now >= last && now - last < DEBOUNCE_MS) return;
            if (LAST_TRIGGER.compareAndSet(last, now)) break;
        }
        Thread t = new Thread(new Runnable() {
            @Override
            public void run() {
                runTrigger();
            }
        }, "mu-hook-trigger");
        t.setDaemon(true);
        t.start();
    }

    private static void runTrigger() {
        Process p = null;
        BufferedReader r = null;
        try {
            p = startSu(CMD_PREFIX + "trigger");
            if (p == null) return;
            r = new BufferedReader(new InputStreamReader(p.getInputStream()));
            String marker = null;
            String line;
            while ((line = r.readLine()) != null) {
                if (line.startsWith("MU_HOOK\t")) {
                    marker = line;
                    break;
                }
            }
            if (marker == null) {
                drain(r);
                p.waitFor();
                return;
            }
            if (marker.indexOf("PROMPT") >= 0) {
                StringBuilder sb = new StringBuilder();
                while ((line = r.readLine()) != null) sb.append(line).append('\n');
                p.waitFor();
                HookRules.Prompt info = HookRules.parsePrompt(sb.toString());
                Log.i(TAG, "trigger PROMPT upd=" + (info == null ? 0 : info.upd));
                if (info != null && info.upd > 0) showPrompt(info);
            } else {
                Log.i(TAG, "trigger " + marker);
                drain(r);
                p.waitFor();
            }
        } catch (Throwable t) {
            Log.w(TAG, "trigger failed", t);
        } finally {
            try { if (r != null) r.close(); } catch (Throwable ignored) {}
            try { if (p != null) p.destroy(); } catch (Throwable ignored) {}
        }
    }

    private static void triggerUpdate() {
        Thread t = new Thread(new Runnable() {
            @Override
            public void run() {
                Process p = null;
                BufferedReader r = null;
                try {
                    p = startSu(CMD_PREFIX + "update");
                    if (p == null) return;
                    r = new BufferedReader(new InputStreamReader(p.getInputStream()));
                    drain(r);
                    p.waitFor();
                } catch (Throwable t) {
                    Log.w(TAG, "update failed", t);
                } finally {
                    try { if (r != null) r.close(); } catch (Throwable ignored) {}
                    try { if (p != null) p.destroy(); } catch (Throwable ignored) {}
                }
            }
        }, "mu-hook-update");
        t.setDaemon(true);
        t.start();
    }

    private static void drain(BufferedReader r) throws Exception {
        if (r == null) return;
        while (r.readLine() != null) {
            // 消费子进程输出，避免管道写满阻塞
        }
    }

    private static Process startSu(String command) {
        String[] paths = {
                "/system/bin/su", "/debug_ramdisk/su", "/data/adb/ksu/bin/su", "/system/xbin/su"
        };
        for (int i = 0; i < paths.length; i++) {
            String path = paths[i];
            try {
                if (!new File(path).canExecute()) continue;
                ProcessBuilder pb = new ProcessBuilder(path, "-c", command);
                pb.redirectErrorStream(true);
                return pb.start();
            } catch (Throwable ignored) {
            }
        }
        try {
            ProcessBuilder pb = new ProcessBuilder("su", "-c", command);
            pb.redirectErrorStream(true);
            return pb.start();
        } catch (Throwable t) {
            Log.w(TAG, "cannot start su", t);
            return null;
        }
    }

    private static void loadUrlsAsync() {
        Thread t = new Thread(new Runnable() {
            @Override
            public void run() {
                Process p = null;
                BufferedReader r = null;
                try {
                    p = startSu(CMD_PREFIX + "urls");
                    if (p == null) return;
                    r = new BufferedReader(new InputStreamReader(p.getInputStream()));
                    Set<String> set = new HashSet<String>();
                    String line;
                    while ((line = r.readLine()) != null) {
                        line = line.trim();
                        if (line.startsWith("http://") || line.startsWith("https://")) set.add(line);
                    }
                    p.waitFor();
                    Set<String> hosts = new HashSet<String>();
                    for (String u : set) {
                        String h = hostOfUrl(u);
                        if (h != null) hosts.add(h);
                    }
                    updateUrls = Collections.unmodifiableSet(set);
                    updateHosts = Collections.unmodifiableSet(hosts);
                    urlsLoaded = true;
                    Log.i(TAG, "updateJson urls loaded: " + set.size() + ", hosts: " + hosts.size());
                } catch (Throwable t) {
                    Log.w(TAG, "load updateJson urls failed", t);
                } finally {
                    try { if (r != null) r.close(); } catch (Throwable ignored) {}
                    try { if (p != null) p.destroy(); } catch (Throwable ignored) {}
                }
            }
        }, "mu-hook-urls");
        t.setDaemon(true);
        t.start();
    }

    /* ---------- 确认弹窗 ---------- */

    private static void showPrompt(final HookRules.Prompt info) {
        if (!DIALOG_SHOWING.compareAndSet(false, true)) return;
        final Looper main = Looper.getMainLooper();
        if (main == null) {
            DIALOG_SHOWING.set(false);
            return;
        }
        new Handler(main).post(new Runnable() {
            @Override
            public void run() {
                try {
                    WeakReference<Activity> ref = resumedActivity;
                    final Activity act = ref != null ? ref.get() : null;
                    if (!resumed || act == null || act.isFinishing() || act.isDestroyed()) {
                        DIALOG_SHOWING.set(false);
                        return;
                    }
                    StringBuilder msg = new StringBuilder();
                    msg.append("发现 ").append(info.upd).append(" 个可更新模块");
                    if (!info.names.isEmpty()) {
                        msg.append("：\n");
                        int show = Math.min(4, info.names.size());
                        for (int i = 0; i < show; i++) {
                            if (i > 0) msg.append("、");
                            msg.append(info.names.get(i));
                        }
                        if (info.upd > show) msg.append(" 等");
                    }
                    msg.append("\n\n是否立即下载并交给 KernelSU 安装？");
                    AlertDialog dialog = new AlertDialog.Builder(act)
                            .setTitle("发现可更新模块")
                            .setMessage(msg.toString())
                            .setNegativeButton("稍后", null)
                            .setPositiveButton("立即更新", new DialogInterface.OnClickListener() {
                                @Override
                                public void onClick(DialogInterface d, int which) {
                                    triggerUpdate();
                                }
                            })
                            .setOnDismissListener(new DialogInterface.OnDismissListener() {
                                @Override
                                public void onDismiss(DialogInterface d) {
                                    DIALOG_SHOWING.set(false);
                                }
                            })
                            .create();
                    dialog.show();
                    Log.i(TAG, "prompt shown upd=" + info.upd);
                } catch (Throwable t) {
                    DIALOG_SHOWING.set(false);
                    Log.w(TAG, "show dialog failed", t);
                }
            }
        });
    }
}
