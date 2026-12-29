package io.github.cheesestrap.app;

import android.system.Os;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

/**
 * Runs as the shell user, in a process shizuku starts for us. All it can do is
 * write the one file roblox reads its settings from, and close roblox.
 */
public class FlagWriter extends IFlagWriter.Stub {
    private static final String FILE = "/data/local/tmp/ClientAppSettings.json";

    @Override
    public void destroy() {
        System.exit(0);
    }

    @Override
    public String write(String flags) {
        try {
            // roblox only looks at the file while it starts
            int code = new ProcessBuilder("am", "force-stop", MainActivity.ROBLOX)
                    .start().waitFor();
            if (code != 0) return "roblox could not be closed";

            File file = new File(FILE);
            if (flags.isEmpty()) {
                return file.delete() || !file.exists() ? null : "the old settings are stuck";
            }
            // never half a file, whatever happens in between
            String fresh = FILE + ".cheesestrap";
            try (FileOutputStream out = new FileOutputStream(fresh)) {
                out.write(flags.getBytes(StandardCharsets.UTF_8));
            }
            Os.chmod(fresh, 0644);
            Os.rename(fresh, FILE);
            return null;
        } catch (Exception e) {
            return String.valueOf(e.getMessage());
        }
    }
}
