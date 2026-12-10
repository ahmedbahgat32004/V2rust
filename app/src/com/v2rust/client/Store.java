package com.v2rust.client;

import android.content.Context;
import android.content.SharedPreferences;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

/** Servers and settings, kept in shared preferences as JSON. */
public final class Store {

    private final SharedPreferences p;

    public Store(Context c) {
        p = c.getSharedPreferences("v2rust", Context.MODE_PRIVATE);
    }

    public boolean ipv6() {
        return p.getBoolean("ipv6", false);
    }

    public void setIpv6(boolean v) {
        p.edit().putBoolean("ipv6", v).apply();
    }

    public String activeRaw() {
        return p.getString("active", "");
    }

    public void setActiveRaw(String raw) {
        p.edit().putString("active", raw == null ? "" : raw).apply();
    }

    public List<Config.Server> servers() {
        List<Config.Server> out = new ArrayList<>();
        try {
            JSONArray a = new JSONArray(p.getString("servers", "[]"));
            for (int i = 0; i < a.length(); i++) out.add(Config.Server.fromJson(a.getJSONObject(i)));
        } catch (Exception ignored) {
        }
        return out;
    }

    private void save(List<Config.Server> list) {
        JSONArray a = new JSONArray();
        try {
            for (Config.Server s : list) a.put(s.toJson());
        } catch (Exception ignored) {
        }
        p.edit().putString("servers", a.toString()).apply();
    }

    public void add(Config.Server s) {
        List<Config.Server> list = servers();
        for (int i = 0; i < list.size(); i++) {
            if (list.get(i).raw.equals(s.raw)) {
                list.set(i, s);
                save(list);
                return;
            }
        }
        list.add(s);
        save(list);
    }

    public void remove(Config.Server s) {
        List<Config.Server> list = servers();
        for (int i = 0; i < list.size(); i++) {
            if (list.get(i).raw.equals(s.raw)) {
                list.remove(i);
                break;
            }
        }
        save(list);
    }
}
