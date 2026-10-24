package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;

import org.junit.Test;

public class CodecTest {
    @Test
    public void packageNames() {
        assertTrue(Codec.isPackageName("com.google.android.youtube.tv"));
        for (String bad : new String[] {"", "com", "com.", "1a.b", "a b.c", "a.b;c", "a..b", null}) {
            assertFalse(String.valueOf(bad), Codec.isPackageName(bad));
        }
    }

    @Test
    public void corruptPackageListsAreFiltered() {
        String stored = "com.a.b\n\u0000garbage\ncom.a.b\n  com.c.d  \n../../etc\n";
        assertEquals(Arrays.asList("com.a.b", "com.c.d"), Codec.decodePackages(stored, 10));
        assertEquals(Arrays.asList("com.a.b"), Codec.decodePackages(stored, 1));
        assertEquals(0, Codec.decodePackages(null, 10).size());
    }

    @Test
    public void mapRoundTrip() {
        Map<String, String> m = new HashMap<>();
        m.put("scene", "strata");
        m.put("x", "a=b");
        assertEquals(m, Codec.decodeMap(Codec.encodeMap(m)));
        assertEquals(0, Codec.decodeMap("no equals here\n=nokey").size());
    }
}
