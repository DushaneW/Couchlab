package app.couchlab.tv.core;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

public class FramePacerTest {
    private static int drawsInOneSecond(double refreshHz, int intervalMs) {
        FramePacer p = new FramePacer();
        long vsync = (long) (1e9 / refreshHz);
        int n = 0;
        for (long t = 0; t < 1_000_000_000L; t += vsync) {
            if (p.due(t, intervalMs)) {
                n++;
            }
        }
        return n;
    }

    @Test
    public void framesFollowTheRequestedRateOnCommonRefreshRates() {
        assertEquals("every 2nd refresh at 60 Hz", 30, drawsInOneSecond(60, 33), 1);
        assertEquals("every 4th refresh at 60 Hz", 15, drawsInOneSecond(60, 66), 1);
        assertEquals(30, drawsInOneSecond(59.94, 33), 1);
        assertEquals(25, drawsInOneSecond(50, 33), 1);
    }

    @Test
    public void aStallDoesNotCauseABurstOfCatchUpFrames() {
        FramePacer p = new FramePacer();
        long ms = 1_000_000L;
        p.due(0, 33);
        // The main thread was busy for half a second.
        assertEquals(true, p.due(500 * ms, 33));
        assertEquals("next one waits a full interval", false, p.due(517 * ms, 33));
        assertEquals(true, p.due(534 * ms, 33));
    }
}
