// Masters the rendered films' audio in place: about -14 LUFS integrated, true peak under -1 dBFS.
// Video is copied untouched. Run by `npm run render` after both cuts are rendered.
import { execFileSync } from "node:child_process";
import { renameSync } from "node:fs";

for (const cut of ["16x9", "9x16"]) {
  const src = `out/kairo-launch-${cut}.mp4`;
  const tmp = `out/kairo-launch-${cut}.master.mp4`;
  execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-i", src, "-c:v", "copy", "-af", "loudnorm=I=-14:TP=-1.5:LRA=11,aresample=48000", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", tmp]);
  renameSync(tmp, src);
  console.log(`${src}: mastered`);
}
