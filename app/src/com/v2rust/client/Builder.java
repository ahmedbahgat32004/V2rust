package com.v2rust.client;

import org.json.JSONArray;
import org.json.JSONObject;

/** Emits the same config object the Windows client emits, except for the tun inbound. */
public final class Builder {

    private static String wsPath(String p) {
        if (p == null || p.isEmpty()) return "/";
        return p.startsWith("/") ? p : "/" + p;
    }

    private static void browserHeaders(JSONObject h) throws Exception {
        h.put("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Safari/537.36");
        h.put("Accept", "*/*");
        h.put("Accept-Language", "en-US,en;q=0.9");
        h.put("Cache-Control", "no-cache");
        h.put("DNT", "1");
        h.put("Pragma", "no-cache");
        h.put("Sec-CH-UA", "\"Chromium\";v=\"152\", \"Not?A_Brand\";v=\"24\", \"Google Chrome\";v=\"152\"");
        h.put("Sec-CH-UA-Mobile", "?0");
        h.put("Sec-CH-UA-Platform", "\"Windows\"");
        h.put("Sec-Fetch-Dest", "empty");
        h.put("Sec-Fetch-Mode", "websocket");
        h.put("Sec-Fetch-Site", "same-origin");
    }

    public static JSONObject outbound(Config.Server s) throws Exception {
        JSONObject ob = new JSONObject();
        ob.put("type", s.type);
        ob.put("tag", "proxy");
        ob.put("server", s.host);
        ob.put("server_port", s.port);
        ob.put("uuid", s.uuid);
        ob.put("domain_resolver", "bootstrap");
        if ("vmess".equals(s.type)) {
            ob.put("alter_id", s.alterId);
            ob.put("security", s.security == null || s.security.isEmpty() ? "auto" : s.security);
        }
        if (s.tls) {
            JSONObject tls = new JSONObject();
            tls.put("enabled", true);
            // A link may carry no sni. The ws Host header is the name the server is
            // reached as (a Cloudflare-fronted host, typically), so it is the right
            // fallback; the plain address is only the last resort.
            String serverName = s.sni;
            if (serverName == null || serverName.isEmpty()) serverName = s.hostHeader;
            if (serverName == null || serverName.isEmpty()) serverName = s.host;
            tls.put("server_name", serverName);
            // Never relaxed, whatever the link says: a share link cannot switch off
            // certificate checking. There is no switch for it in the app either.
            tls.put("insecure", false);
            if (s.fp != null && !s.fp.isEmpty()) {
                tls.put("utls", new JSONObject().put("enabled", true).put("fingerprint", s.fp));
            }
            if (s.alpn != null && !s.alpn.isEmpty()) {
                JSONArray alpn = new JSONArray();
                for (String a : s.alpn.split(",")) {
                    String t = a.trim();
                    if (!t.isEmpty()) alpn.put(t);
                }
                if (alpn.length() > 0) tls.put("alpn", alpn);
            }
            ob.put("tls", tls);
        }
        if ("ws".equals(s.net)) {
            JSONObject tr = new JSONObject();
            tr.put("type", "ws");
            tr.put("path", wsPath(s.path));
            JSONObject headers = new JSONObject();
            if (s.hostHeader != null && !s.hostHeader.isEmpty()) headers.put("Host", s.hostHeader);
            if (s.fp != null && !s.fp.isEmpty()) browserHeaders(headers);
            if (headers.length() > 0) tr.put("headers", headers);
            ob.put("transport", tr);
        } else if ("grpc".equals(s.net)) {
            JSONObject tr = new JSONObject();
            tr.put("type", "grpc");
            tr.put("service_name", s.serviceName == null ? "" : s.serviceName);
            ob.put("transport", tr);
        }
        return ob;
    }

    /**
     * Plain direct outbound for the bootstrap DNS server only. sing-box refuses a DNS
     * server that detours to an outbound with no options set, so this one carries a
     * connect timeout; nothing else uses it and no route rule or user lookup can reach it.
     */
    private static JSONObject bootstrapOutbound() throws Exception {
        return new JSONObject()
            .put("type", "direct")
            .put("tag", "bootstrap-direct")
            .put("connect_timeout", "5s");
    }

    /**
     * DNS for the tunnel. "remote" carries user lookups through the proxy. "bootstrap"
     * resolves the proxy server's own hostname over the underlying network, because
     * Android has no system resolver the core could use before the tunnel is up; it is
     * referenced only by the proxy outbound, never by the DNS module, so a user query
     * cannot reach it.
     */
    private static JSONObject dnsBlock(boolean withStrategy) throws Exception {
        JSONObject tcp = new JSONObject();
        tcp.put("type", "tcp");
        tcp.put("tag", "remote");
        tcp.put("server", "1.1.1.1");
        tcp.put("detour", "proxy");
        JSONObject bootstrap = new JSONObject();
        bootstrap.put("type", "udp");
        bootstrap.put("tag", "bootstrap");
        bootstrap.put("server", "1.1.1.1");
        bootstrap.put("detour", "bootstrap-direct");
        JSONObject local = new JSONObject();
        local.put("type", "local");
        local.put("tag", "local");
        JSONObject dns = new JSONObject();
        dns.put("servers", new JSONArray().put(tcp).put(local).put(bootstrap));
        dns.put("final", "remote");
        if (withStrategy) dns.put("strategy", "prefer_ipv4");
        return dns;
    }

    /** The full-tunnel config. Only the tun inbound differs from the Windows client. */
    public static String build(Config.Server s, boolean ipv6) throws Exception {
        JSONObject root = new JSONObject();
        root.put("log", new JSONObject().put("level", "info").put("timestamp", true));
        root.put("dns", dnsBlock(true));

        JSONObject tun = new JSONObject();
        tun.put("type", "tun");
        tun.put("tag", "tun-in");
        tun.put("address", new JSONArray().put(Config.TUN4).put(Config.TUN6));
        tun.put("mtu", Config.MTU);
        tun.put("auto_route", true);
        tun.put("stack", "gvisor");
        root.put("inbounds", new JSONArray().put(tun));

        JSONObject direct = new JSONObject().put("type", "direct").put("tag", "direct");
        root.put("outbounds", new JSONArray().put(outbound(s)).put(direct).put(bootstrapOutbound()));

        JSONArray rules = new JSONArray();
        rules.put(new JSONObject().put("action", "sniff"));
        rules.put(new JSONObject().put("protocol", "dns").put("action", "hijack-dns"));
        rules.put(new JSONObject().put("ip_is_private", true).put("outbound", "direct"));
        if (!ipv6) rules.put(new JSONObject().put("ip_version", 6).put("action", "reject"));

        JSONObject route = new JSONObject();
        route.put("rules", rules);
        route.put("final", "proxy");
        route.put("auto_detect_interface", true);
        route.put("default_domain_resolver", "local");
        root.put("route", route);
        return root.toString(2);
    }

    /** Socks-only config on loopback, used to time a server without connecting the tunnel. */
    public static String buildProxy(Config.Server s, int socksPort) throws Exception {
        JSONObject root = new JSONObject();
        root.put("log", new JSONObject().put("level", "warn").put("timestamp", true));
        root.put("dns", dnsBlock(false));

        JSONObject socks = new JSONObject();
        socks.put("type", "socks");
        socks.put("tag", "socks-in");
        socks.put("listen", "127.0.0.1");
        socks.put("listen_port", socksPort);
        root.put("inbounds", new JSONArray().put(socks));

        JSONObject ob = outbound(s);
        JSONObject direct = new JSONObject().put("type", "direct").put("tag", "direct");
        root.put("outbounds", new JSONArray().put(ob).put(direct).put(bootstrapOutbound()));

        JSONObject route = new JSONObject();
        route.put("rules", new JSONArray());
        route.put("final", "proxy");
        route.put("auto_detect_interface", true);
        route.put("default_domain_resolver", "remote");
        root.put("route", route);
        return root.toString(2);
    }
}
