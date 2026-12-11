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
        String base = "vless://5840fa1b-28e7-4f8a-aad2-d18b5401a187@www.nagwa.com:";
        String host = "www.nagwa.com.ahmedmedo.bond";

        JSONObject explicit = proxy(base + "443?encryption=none&type=ws&host=" + host
            + "&path=%2Fahmedmedo&security=tls&sni=explicit-sni.example.com#t");
        check("sni present", "explicit-sni.example.com", serverName(explicit));
        check("sni present keeps the Host header", host, hostHeader(explicit));

        JSONObject fromHost = proxy(base + "443?encryption=none&type=ws&host=" + host
            + "&path=%2Fahmedmedo&security=tls#t");
        check("sni absent falls back to the Host header", host, serverName(fromHost));
        check("sni absent still sends the Host header", host, hostHeader(fromHost));

        JSONObject fromAddress = proxy(base + "443?encryption=none&type=ws&path=%2Fahmedmedo&security=tls#t");
        check("no sni and no Host header falls back to the address", "www.nagwa.com", serverName(fromAddress));

        JSONObject plain = proxy(base + "80?encryption=none&type=ws&host=" + host
            + "&headerType=none&path=%2Fahmedmedo#%40SWEDI");
        check("port 80 carries no TLS block", null, plain.optJSONObject("tls"));
        check("port 80 keeps the Host header", host, hostHeader(plain));
        check("port 80 keeps the port", Integer.valueOf(80), Integer.valueOf(plain.getInt("server_port")));

        JSONObject vmess = proxy("vmess://" + java.util.Base64.getEncoder().encodeToString(
            ("{\"v\":\"2\",\"ps\":\"t\",\"add\":\"www.nagwa.com\",\"port\":\"443\",\"id\":"
                + "\"5840fa1b-28e7-4f8a-aad2-d18b5401a187\",\"aid\":\"0\",\"net\":\"ws\","
                + "\"type\":\"none\",\"host\":\"" + host + "\",\"path\":\"/ahmedmedo\",\"tls\":\"tls\"}")
                .getBytes(java.nio.charset.StandardCharsets.UTF_8)));
        check("vmess without sni uses the Host header", host, serverName(vmess));

        if (failures > 0) {
            System.err.println(failures + " config case(s) failed");
            System.exit(1);
        }
        System.out.println("PASS: " + checks + " config cases");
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
