/**
 * A person reading Isaiah 40 aloud: Simon Wainwright, for LibriVox (public domain),
 * https://archive.org/details/isaiah_kjv_1107_librivox. Trimmed to the book, the chapter and
 * verse 31, with a little room echo. Times are seconds into public/audio/isaiah-40.mp3.
 */
export const HEARD: [string, number][] = [
  ["The", 0], ["book", 0.2], ["of", 0.45], ["Isaiah,", 0.7], ["chapter", 1.85], ["forty.", 2.3],
];

export const VERSE: [string, number][] = [
  ["But", 3.5], ["they", 3.7], ["that", 4.5], ["wait", 4.7], ["upon", 5.0], ["the", 5.4], ["LORD", 5.65],
  ["shall", 6.05], ["renew", 6.35], ["their", 6.6], ["strength;", 7.05], ["they", 8.0], ["shall", 8.1],
  ["mount", 8.25], ["up", 8.5], ["with", 8.85], ["wings", 9.4], ["as", 9.8], ["eagles.", 10.45],
];

/** Two words into the verse is enough: it goes up here, while the reader carries on. */
export const LANDS = 3.9;
export const ENDS = 11.6;

/** Browsers only allow sound after a click, so unlock() must run inside one. */
export function createVoice(): { unlock: () => void; play: (elapsed: () => number) => void; stop: () => void } {
  let context: AudioContext | null = null;
  let clip: Promise<AudioBuffer> | null = null;
  let playing: { source: AudioBufferSourceNode; gain: GainNode } | null = null;
  let turn = 0;

  const stop = (): void => {
    turn += 1;
    if (!playing || !context) return;
    const { source, gain } = playing;
    playing = null;
    gain.gain.setTargetAtTime(0, context.currentTime, 0.12);
    source.stop(context.currentTime + 0.7);
  };

  return {
    unlock() {
      context ??= new AudioContext();
      const ctx = context;
      void ctx.resume();
      clip ??= fetch("/audio/isaiah-40.mp3")
        .then((r) => {
          if (!r.ok) throw new Error(`Voice clip: ${r.status}`);
          return r.arrayBuffer();
        })
        .then((data) => ctx.decodeAudioData(data));
      // The captions tell the same story, so a clip that fails to load is tried again next time.
      clip.catch(() => {
        clip = null;
      });
    },
    play(elapsed) {
      stop();
      const mine = turn;
      const ctx = context;
      if (!ctx || !clip) return;
      clip.then(
        (buffer) => {
          const from = elapsed();
          if (mine !== turn || from >= buffer.duration) return;
          const source = ctx.createBufferSource();
          const gain = ctx.createGain();
          source.buffer = buffer;
          source.connect(gain).connect(ctx.destination);
          source.start(0, Math.max(0, from));
          playing = { source, gain };
        },
        () => undefined,
      );
    },
    stop,
  };
}
