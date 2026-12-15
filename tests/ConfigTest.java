import com.v2rust.client.Builder;
import com.v2rust.client.Config;

import org.json.JSONObject;

/**
 * Checks the parts of the generated config that a share link can get wrong.
 *
 * The TLS server name is the one that bites: a Cloudflare-fronted host answers only
 * for its own name, so when a link carries no sni the ws Host header has to win over
 * the bare address. Run with ci/test-config.sh.
 */
public final class ConfigTest {

    private static int failures;
    private static int checks;

    public static void main(String[] args) throws Exception {
        if (args.length > 1 && "--emit".equals(args[0])) {
            emit(new java.io.File(args[1]));
            return;
        }
        String base = "vless://11111111-2222-3333-4444-555555555555@example.com:";
        String host = "cdn.example.com";

        JSONObject explicit = proxy(base + "443?encryption=none&type=ws&host=" + host
            + "&path=%2Fws&security=tls&sni=sni.example.com#t");
        check("sni present", "sni.example.com", serverName(explicit));
        check("sni present keeps the Host header", host, hostHeader(explicit));

        JSONObject fromHost = proxy(base + "443?encryption=none&type=ws&host=" + host
            + "&path=%2Fws&security=tls#t");
        check("sni absent falls back to the Host header", host, serverName(fromHost));
        check("sni absent still sends the Host header", host, hostHeader(fromHost));

        JSONObject fromAddress = proxy(base + "443?encryption=none&type=ws&path=%2Fws&security=tls#t");
        check("no sni and no Host header falls back to the address", "example.com", serverName(fromAddress));

        JSONObject relaxed = proxy(base + "443?encryption=none&type=ws&security=tls&allowInsecure=1#t");
        check("a link cannot switch off certificate checks",
            Boolean.FALSE, relaxed.getJSONObject("tls").get("insecure"));

        JSONObject plain = proxy(base + "80?encryption=none&type=ws&host=" + host
            + "&headerType=none&path=%2Fws#t");
        check("port 80 carries no TLS block", null, plain.optJSONObject("tls"));
        check("port 80 keeps the Host header", host, hostHeader(plain));
        check("port 80 keeps the port", Integer.valueOf(80), Integer.valueOf(plain.getInt("server_port")));

        JSONObject vmess = proxy("vmess://" + java.util.Base64.getEncoder().encodeToString(
            ("{\"v\":\"2\",\"ps\":\"t\",\"add\":\"example.com\",\"port\":\"443\",\"id\":"
                + "\"11111111-2222-3333-4444-555555555555\",\"aid\":\"0\",\"net\":\"ws\","
                + "\"type\":\"none\",\"host\":\"" + host + "\",\"path\":\"/ws\",\"tls\":\"tls\"}")
                .getBytes(java.nio.charset.StandardCharsets.UTF_8)));
        check("vmess without sni uses the Host header", host, serverName(vmess));

        if (failures > 0) {
            System.err.println(failures + " config case(s) failed");
            System.exit(1);
        }
        System.out.println("PASS: " + checks + " config cases");
    }

    /**
     * Writes the two configs the app can hand the core: the one Builder builds, and the
     * same one with the log block the mobile service adds. ci/test-config.sh feeds both
     * to the core's own checker, so a field the core does not know cannot ship.
     */
    private static void emit(java.io.File dir) throws Exception {
        Config.Server server = Config.parse(
            "vless://11111111-2222-3333-4444-555555555555@10.0.2.2:8443?type=tcp&security=none&encryption=none#CI");
        String built = Builder.build(server, true);
        write(new java.io.File(dir, "builder.json"), built);
        JSONObject withLog = new JSONObject(built);
        withLog.put("log", new JSONObject()
            .put("level", "info")
            .put("timestamp", true)
            .put("output", "/data/user/0/com.v2rust.client/files/core.log"));
        write(new java.io.File(dir, "log.json"), withLog.toString(2));
        System.out.println("wrote builder.json and log.json");
    }

    private static void write(java.io.File file, String content) throws Exception {
        try (java.io.Writer writer = new java.io.OutputStreamWriter(
                new java.io.FileOutputStream(file), java.nio.charset.StandardCharsets.UTF_8)) {
            writer.write(content);
        }
    }

    private static JSONObject proxy(String link) throws Exception {
        Config.Server s = Config.parse(link);
        JSONObject root = new JSONObject(Builder.build(s, true));
        for (int i = 0; i < root.getJSONArray("outbounds").length(); i++) {
            JSONObject ob = root.getJSONArray("outbounds").getJSONObject(i);
            if ("proxy".equals(ob.optString("tag"))) return ob;
        }
        throw new AssertionError("no proxy outbound for " + link);
    }

    private static String serverName(JSONObject proxy) {
        JSONObject tls = proxy.optJSONObject("tls");
        return tls == null ? null : tls.optString("server_name", null);
    }

    private static String hostHeader(JSONObject proxy) {
        JSONObject tr = proxy.optJSONObject("transport");
        JSONObject headers = tr == null ? null : tr.optJSONObject("headers");
        return headers == null ? null : headers.optString("Host", null);
    }

    private static void check(String name, Object expected, Object actual) {
        checks++;
        if (expected == null ? actual == null : expected.equals(actual)) {
            System.out.println("ok   " + name);
        } else {
            failures++;
            System.out.println("FAIL " + name + ": expected " + expected + ", got " + actual);
        }
    }
}
