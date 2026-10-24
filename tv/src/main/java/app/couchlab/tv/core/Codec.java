package app.couchlab.tv.core;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Text encodings for stored preferences. Decoding never throws: corrupt
 * entries are dropped so a damaged preferences file cannot stop the launcher
 * from starting.
 */
public final class Codec {
    private Codec() {}

    public static boolean isPackageName(String s) {
        if (s == null || s.isEmpty() || s.length() > 255) {
            return false;
        }
        String[] parts = s.split("\\.", -1);
        if (parts.length < 2) {
            return false;
        }
        for (String part : parts) {
            if (part.isEmpty() || !Character.isLetter(part.charAt(0)) || part.charAt(0) > 'z') {
                return false;
            }
            for (int i = 0; i < part.length(); i++) {
                char c = part.charAt(i);
                boolean ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
                if (!ok) {
                    return false;
                }
            }
        }
        return true;
    }

    public static String encodeList(List<String> items) {
        StringBuilder b = new StringBuilder();
        for (String s : items) {
            if (b.length() > 0) {
                b.append('\n');
            }
            b.append(s);
        }
        return b.toString();
    }

    /** Valid, distinct package names in order, at most {@code max}. */
    public static List<String> decodePackages(String text, int max) {
        List<String> out = new ArrayList<>();
        if (text == null) {
            return out;
        }
        for (String line : text.split("\n")) {
            String s = line.trim();
            if (isPackageName(s) && !out.contains(s) && out.size() < max) {
                out.add(s);
            }
        }
        return out;
    }

    /** {@code key=value} lines. Lines without '=' are ignored. */
    public static String encodeMap(Map<String, String> m) {
        StringBuilder b = new StringBuilder();
        for (Map.Entry<String, String> e : m.entrySet()) {
            b.append(e.getKey()).append('=').append(e.getValue().replace('\n', ' ')).append('\n');
        }
        return b.toString();
    }

    public static Map<String, String> decodeMap(String text) {
        Map<String, String> m = new LinkedHashMap<>();
        if (text == null) {
            return m;
        }
        for (String line : text.split("\n")) {
            int i = line.indexOf('=');
            if (i > 0) {
                m.put(line.substring(0, i).trim(), line.substring(i + 1).trim());
            }
        }
        return m;
    }
}
