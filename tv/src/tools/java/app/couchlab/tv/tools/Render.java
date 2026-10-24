package app.couchlab.tv.tools;

import java.awt.Graphics2D;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import javax.imageio.ImageIO;

import app.couchlab.tv.core.AmbientOverlay;
import app.couchlab.tv.core.AmbientSettings;
import app.couchlab.tv.core.FocusGrid;
import app.couchlab.tv.core.HomeModel;
import app.couchlab.tv.core.HomeRenderer;
import app.couchlab.tv.core.Scenes;
import app.couchlab.tv.core.SettingsModel;

/**
 * Renders the TV app's own drawing code on the JVM.
 *
 * <pre>
 *   Render art     &lt;fontDir&gt; &lt;resDir&gt;     launcher banner and icon (committed resources)
 *   Render preview &lt;fontDir&gt; &lt;outDir&gt;     documentation previews
 * </pre>
 *
 * Previews are not Android screenshots: they run the same core renderers
 * through Java2D, and the home screen uses invented sample apps with
 * generated tiles instead of real app banners.
 */
public final class Render {
    private Render() {}

    public static void main(String[] args) throws IOException {
        if (args.length != 3) {
            System.err.println("usage: Render (art|preview) <fontDir> <outDir>");
            System.exit(2);
        }
        File fonts = new File(args[1]);
        File out = new File(args[2]);
        if ("art".equals(args[0])) {
            art(fonts, out);
        } else if ("preview".equals(args[0])) {
            previews(fonts, out);
        } else {
            System.err.println("unknown mode " + args[0]);
            System.exit(2);
        }
    }

    interface Drawing {
        void draw(Java2DPainter p, int w, int h);
    }

    static BufferedImage render(File fonts, int w, int h, Drawing d) {
        BufferedImage img = new BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = img.createGraphics();
        try {
            d.draw(new Java2DPainter(g, fonts), w, h);
        } finally {
            g.dispose();
        }
        return img;
    }

    static void write(BufferedImage img, File f) throws IOException {
        File dir = f.getParentFile();
        if (dir != null && !dir.isDirectory() && !dir.mkdirs()) {
            throw new IOException("cannot create " + dir);
        }
        // Launcher art is opaque; dropping alpha keeps the PNGs small.
        BufferedImage rgb = new BufferedImage(img.getWidth(), img.getHeight(), BufferedImage.TYPE_INT_RGB);
        Graphics2D g = rgb.createGraphics();
        g.drawImage(img, 0, 0, null);
        g.dispose();
        if (!ImageIO.write(rgb, "png", f)) {
            throw new IOException("no PNG writer");
        }
        System.out.println("wrote " + f);
    }

    static void art(File fonts, File res) throws IOException {
        BufferedImage banner = render(fonts, 320, 180, (p, w, h) -> {
            Scenes.byId("low_tide").draw(p, w, h, 1800);
            p.verticalGradient(0, h * 0.45f, w, h, new int[] {0x0005080D, 0xB305080D}, new float[] {0f, 1f});
            p.text("Couchlab", w * 0.08f, h * 0.84f, h * 0.2f, 0xFFE9F1F5, true, 0);
        });
        write(banner, new File(res, "drawable-xhdpi/banner.png"));
        BufferedImage icon = render(fonts, 96, 96, (p, w, h) -> {
            p.save();
            p.translate(-w * 0.55f, 0);
            Scenes.byId("low_tide").draw(p, w * 16f / 9f, h, 1800);
            p.restore();
        });
        write(icon, new File(res, "drawable-xhdpi/icon.png"));
    }

    static final String[] SAMPLE_APPS = {
        "Riverside Video", "Podcasts", "Weather Desk", "Music Room", "Retro Arcade", "News Hour",
        "Home Cameras", "Kids Corner", "Photo Frame", "Fitness Flow", "Live Radio",
    };

    static HomeModel sampleModel() {
        HomeModel m = new HomeModel();
        List<HomeModel.Tile> tiles = new ArrayList<>();
        for (String name : SAMPLE_APPS) {
            String id = "org.example." + name.toLowerCase().replace(' ', '_');
            tiles.add(new HomeModel.Tile(id, name, HomeModel.Kind.APP));
        }
        m.setApps(tiles);
        m.setPinned(Arrays.asList("org.example.riverside_video", "org.example.podcasts", "org.example.music_room"));
        m.setColumns(6);
        m.grid.reset();
        m.grid.move(FocusGrid.Direction.RIGHT);
        return m;
    }

    static void previews(File fonts, File out) throws IOException {
        for (int[] size : new int[][] {{1920, 1080}, {3840, 2160}}) {
            final HomeModel m = sampleModel();
            final HomeRenderer.Frame f = new HomeRenderer.Frame();
            f.time = "21:40";
            f.date = "Friday 23 October";
            BufferedImage img = render(fonts, size[0], size[1], (p, w, h) -> {
                Scenes.byId("low_tide").draw(p, w, h, 1800);
                HomeRenderer.draw(p, w, h, m, f);
            });
            write(img, new File(out, "home-" + size[1] + "p.png"));
        }
        for (Scenes.Scene s : Scenes.ALL) {
            final AmbientSettings settings = new AmbientSettings();
            settings.brightness = 1f;
            BufferedImage img = render(fonts, 1920, 1080, (p, w, h) -> {
                s.draw(p, w, h, 1800);
                AmbientOverlay.draw(p, w, h, 0L, "21:40", "Friday 23 October", settings);
            });
            write(img, new File(out, "ambient-" + s.id() + ".png"));
        }
        final SettingsModel sm = new SettingsModel(new AmbientSettings(), false, 0);
        sm.moveFocus(1);
        BufferedImage img = render(fonts, 1920, 1080, (p, w, h) -> {
            sm.draw(p, w, h);
            float[] r = SettingsModel.previewRect(w, h);
            float pl = r[0];
            float pt = r[1];
            float pw = r[2] - r[0];
            float ph = r[3] - r[1];
            p.roundRect(pl - 6, pt - 6, pl + pw + 6, pt + ph + 6, h * 0.008f, 0xFF05080D);
            p.save();
            p.clipRound(pl, pt, pl + pw, pt + ph, h * 0.005f);
            p.translate(pl, pt);
            Scenes.byId(sm.ambient.sceneId).draw(p, pw, ph, 1800);
            AmbientOverlay.dim(p, pw, ph, sm.ambient.brightness);
            p.restore();
        });
        write(img, new File(out, "settings.png"));
    }
}
