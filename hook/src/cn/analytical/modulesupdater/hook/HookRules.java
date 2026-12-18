package cn.analytical.modulesupdater.hook;

import java.net.URI;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * 纯逻辑规则（不依赖 Android/Xposed），便于在桌面 JVM 上做回归测试。
 */
public final class HookRules {
    private HookRules() {}

    /** 归一化域名：去空白、转小写、去 IPv6 方括号与末尾点。 */
    public static String normalizeHost(String raw) {
        if (raw == null) return null;
        String h = raw.trim().toLowerCase(Locale.ROOT);
        if (h.length() >= 2 && h.charAt(0) == '[' && h.charAt(h.length() - 1) == ']') {
            h = h.substring(1, h.length() - 1);
        }
        while (h.length() > 0 && h.charAt(h.length() - 1) == '.') {
            h = h.substring(0, h.length() - 1);
        }
        return h.length() == 0 ? null : h;
    }

    /** 从 updateJson 地址取域名；解析失败返回 null（忽略该地址）。 */
    public static String hostOfUrl(String url) {
        if (url == null) return null;
        try {
            URI u = new URI(url.trim());
            String scheme = u.getScheme();
            if (scheme == null) return null;
            String s = scheme.toLowerCase(Locale.ROOT);
            if (!"http".equals(s) && !"https".equals(s)) return null;
            return normalizeHost(u.getHost());
        } catch (Throwable t) {
            return null;
        }
    }

    /** 仅按 URL 形状做启发式判断：路径以 update.json 结尾，或文件名含 update 的 .json。 */
    public static boolean isUpdateLike(String lower) {
        if (lower == null) return false;
        int q = lower.indexOf('?');
        String path = q >= 0 ? lower.substring(0, q) : lower;
        if (path.endsWith("/update.json") || path.endsWith("/update.json/")) return true;
        return path.contains("update") && path.endsWith(".json");
    }

    public static final class Prompt {
        public final int upd;
        public final List<String> names;

        Prompt(int upd, List<String> names) {
            this.upd = upd;
            this.names = names;
        }
    }

    /** 解析 check.sh 的机器输出（BEGIN / MOD 行）；无待更新时返回 null。 */
    public static Prompt parsePrompt(String out) {
        if (out == null) return null;
        int upd = 0;
        List<String> names = new ArrayList<String>();
        String[] lines = out.split("\n");
        for (int i = 0; i < lines.length; i++) {
            String line = lines[i];
            if (line.length() == 0) continue;
            String[] f = line.split("\t", -1);
            if (f.length >= 3 && "BEGIN".equals(f[0])) {
                try {
                    upd = Integer.parseInt(f[2]);
                } catch (Throwable ignored) {
                }
            } else if (f.length >= 9 && "MOD".equals(f[0]) && "update".equals(f[8])) {
                String name = f[2];
                if (name == null || name.length() == 0) name = f[1];
                if (name != null && name.length() > 0 && !names.contains(name)) {
                    names.add(name);
                }
            }
        }
        return upd > 0 ? new Prompt(upd, names) : null;
    }
}
