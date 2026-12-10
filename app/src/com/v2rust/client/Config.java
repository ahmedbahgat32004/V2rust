package com.v2rust.client;

import org.json.JSONArray;
import org.json.JSONObject;

import java.net.URI;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.Map;

/** Share-link parsing and the core config, mirroring the Windows client's generator. */
public final class Config {

    public static final String TUN4 = "172.19.0.1/30";
    public static final String TUN6 = "fdfe:dcba:9876::1/126";
    public static final int MTU = 1500;

    public static final class Server {
        public String name = "";
        public String type = "vless";
        public String host = "";
        public int port = 443;
        public String uuid = "";
        public int alterId = 0;
        public String security = "auto";
        public String net = "ws";
        public String path = "/";
        public String hostHeader = "";
        public String sni = "";
        public String fp = "";
        public String alpn = "";
        public String serviceName = "";
        public boolean tls = false;
        public boolean insecure = false;
        public String raw = "";

        public String title() {
            return name.isEmpty() ? host : name;
        }

        public String subtitle() {
            String s = host + ":" + port;
            if (!net.isEmpty() && !"tcp".equals(net)) s += "  " + net;
            if (tls) s += "  tls";
            return s;
        }

        public JSONObject toJson() throws Exception {
            JSONObject o = new JSONObject();
            o.put("name", name); o.put("type", type); o.put("host", host); o.put("port", port);
            o.put("uuid", uuid); o.put("alterId", alterId); o.put("security", security);
            o.put("net", net); o.put("path", path); o.put("hostHeader", hostHeader);
            o.put("sni", sni); o.put("fp", fp); o.put("alpn", alpn);
            o.put("serviceName", serviceName); o.put("tls", tls); o.put("insecure", insecure);
            o.put("raw", raw);
            return o;
        }

        public static Server fromJson(JSONObject o) {
            Server s = new Server();
            s.name = o.optString("name"); s.type = o.optString("type", "vless");
            s.host = o.optString("host"); s.port = o.optInt("port", 443);
            s.uuid = o.optString("uuid"); s.alterId = o.optInt("alterId", 0);
            s.security = o.optString("security", "auto"); s.net = o.optString("net", "ws");
            s.path = o.optString("path", "/"); s.hostHeader = o.optString("hostHeader");
            s.sni = o.optString("sni"); s.fp = o.optString("fp"); s.alpn = o.optString("alpn");
            s.serviceName = o.optString("serviceName");
            s.tls = o.optBoolean("tls"); s.insecure = o.optBoolean("insecure");
            s.raw = o.optString("raw");
            return s;
        }
    }

    private static String dec(String s) {
        if (s == null) return "";
        try {
            return URLDecoder.decode(s, "UTF-8");
        } catch (Exception e) {
            return s;
        }
    }

    private static Map<String, String> query(String raw) {
        Map<String, String> m = new LinkedHashMap<>();
        if (raw == null || raw.isEmpty()) return m;
        for (String part : raw.split("&")) {
            int i = part.indexOf('=');
            if (i < 0) m.put(dec(part), "");
            else m.put(dec(part.substring(0, i)), dec(part.substring(i + 1)));
        }
        return m;
    }

    /** Parses a vless:// or vmess:// link. Anything else is refused with a reason. */
    public static Server parse(String link) throws Exception {
        String l = link == null ? "" : link.trim();
        if (l.startsWith("vmess://")) return parseVmess(l);
        if (l.startsWith("vless://")) return parseVless(l);
        throw new Exception("only vless:// and vmess:// links are supported");
    }

    private static Server parseVless(String l) throws Exception {
        URI u = new URI(l);
        Server s = new Server();
        s.type = "vless";
        s.raw = l;
        s.uuid = u.getUserInfo() == null ? "" : u.getUserInfo();
        s.host = u.getHost() == null ? "" : u.getHost();
        s.port = u.getPort() < 0 ? 443 : u.getPort();
        if (u.getHost() != null && u.getHost().startsWith("[") && u.getHost().endsWith("]")) {
            s.host = u.getHost().substring(1, u.getHost().length() - 1);
        }
        Map<String, String> q = query(u.getRawQuery());
        s.net = q.containsKey("type") ? q.get("type") : "tcp";
        s.path = q.containsKey("path") ? q.get("path") : "/";
        s.hostHeader = q.containsKey("host") ? q.get("host") : "";
        s.sni = q.containsKey("sni") ? q.get("sni") : "";
        s.fp = q.containsKey("fp") ? q.get("fp") : "";
        s.alpn = q.containsKey("alpn") ? q.get("alpn") : "";
        s.serviceName = q.containsKey("serviceName") ? q.get("serviceName") : "";
        s.security = q.containsKey("encryption") ? q.get("encryption") : "none";
        String sec = q.containsKey("security") ? q.get("security") : "none";
        s.tls = "tls".equals(sec) || "reality".equals(sec) || "xtls".equals(sec);
        s.insecure = "1".equals(q.get("allowInsecure")) || "true".equals(q.get("allowInsecure"));
        if (s.host.isEmpty()) throw new Exception("the link has no server address");
        if (s.uuid.isEmpty()) throw new Exception("the link has no uuid");
        s.name = u.getFragment() == null ? "" : dec(u.getFragment());
        return s;
    }

    private static Server parseVmess(String l) throws Exception {
        String body = l.substring("vmess://".length()).trim();
        int hash = body.indexOf('#');
        String frag = "";
        if (hash >= 0) {
            frag = dec(body.substring(hash + 1));
            body = body.substring(0, hash);
        }
        String json;
        try {
            json = new String(Base64.getDecoder().decode(body), StandardCharsets.UTF_8);
        } catch (Exception e) {
            try {
                json = new String(Base64.getUrlDecoder().decode(body), StandardCharsets.UTF_8);
            } catch (Exception e2) {
                throw new Exception("the vmess link is not valid base64");
            }
        }
        JSONObject o = new JSONObject(json);
        Server s = new Server();
        s.type = "vmess";
        s.raw = l;
        s.name = o.optString("ps", frag);
        s.host = o.optString("add");
        s.port = Integer.parseInt(o.optString("port", "443").trim());
        s.uuid = o.optString("id");
        s.alterId = Integer.parseInt(o.optString("aid", "0").trim());
        s.security = o.optString("scy", "auto");
        if (s.security.isEmpty()) s.security = "auto";
        s.net = o.optString("net", "tcp");
        s.path = o.optString("path", "/");
        s.hostHeader = o.optString("host", "");
        s.sni = o.optString("sni", "");
        s.fp = o.optString("fp", "");
        s.alpn = o.optString("alpn", "");
        s.serviceName = o.optString("path", "");
        String t = o.optString("tls", "");
        s.tls = "tls".equals(t) || "reality".equals(t);
        if (s.host.isEmpty()) throw new Exception("the link has no server address");
        if (s.uuid.isEmpty()) throw new Exception("the link has no uuid");
        return s;
    }
}
