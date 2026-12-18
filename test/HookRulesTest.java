import cn.analytical.modulesupdater.hook.HookRules;

public class HookRulesTest {
    private static void check(boolean cond, String msg) {
        if (!cond) throw new IllegalStateException("FAIL: " + msg);
    }

    public static void main(String[] args) {
        check(HookRules.isUpdateLike("https://example.com/update.json"), "update.json");
        check(HookRules.isUpdateLike("https://example.com/a/update.json?x=1"), "update.json query");
        check(HookRules.isUpdateLike("https://example.com/updates.json"), "updates.json");
        check(!HookRules.isUpdateLike("https://example.com/releases/latest"), "latest");
        check(!HookRules.isUpdateLike("https://example.com/update.json.bak"), "bak");
        check(!HookRules.isUpdateLike(null), "null");

        check("raw.githubusercontent.com".equals(HookRules.hostOfUrl("https://raw.githubusercontent.com/a/b/update.json")), "host basic");
        check("github.com".equals(HookRules.hostOfUrl("HTTPS://GitHub.com/a/update.json?x=1")), "host case");
        check("github.com".equals(HookRules.hostOfUrl("https://user:pass@github.com:443/a/update.json")), "host userinfo port");
        check("example.com".equals(HookRules.normalizeHost(" EXAMPLE.com. ")), "normalize trailing dot");
        check("2001:db8::1".equals(HookRules.normalizeHost("[2001:db8::1]")), "normalize ipv6");
        check(HookRules.hostOfUrl("not a url") == null, "host invalid");
        check(HookRules.hostOfUrl("ftp://example.com/update.json") == null, "host ftp ignored");
        check(HookRules.hostOfUrl(null) == null, "host null");
        check(HookRules.normalizeHost("") == null, "normalize empty");

        String out = "BEGIN\t2\t1\t0\t1\t2\n"
                + "MOD\tmu_a\tAlpha\t1.0\t1\t2.0\t2\tdirect\tupdate\n"
                + "MOD\tmu_b\tBeta\t1.0\t1\t1.0\t1\tdirect\tlatest\n"
                + "END\n";
        HookRules.Prompt p = HookRules.parsePrompt(out);
        check(p != null && p.upd == 1 && p.names.size() == 1 && "Alpha".equals(p.names.get(0)), "parse upd=1");
        check(HookRules.parsePrompt("BEGIN\t1\t0\t1\t0\t1\n") == null, "no update -> null");
        check(HookRules.parsePrompt("") == null, "empty -> null");
        check(HookRules.parsePrompt(null) == null, "null -> null");

        String nameFallback = "BEGIN\t1\t1\t0\t0\t1\n"
                + "MOD\tmu_id\t\t1.0\t1\t2.0\t2\tdirect\tupdate\n";
        HookRules.Prompt p2 = HookRules.parsePrompt(nameFallback);
        check(p2 != null && p2.names.size() == 1 && "mu_id".equals(p2.names.get(0)), "fallback id");

        System.out.println("PASS HookRulesTest");
    }
}
