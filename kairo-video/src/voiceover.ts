// One voiceover line per scene, in play order. Every claim is backed in README.md ("Claims").
// scripts/voiceover.ts reads the whole script as one take and cuts it into public/voiceover/<id>.mp3.
// `lead` is how many frames into its scene the line starts; `min` is the scene's shortest length in frames.
export const VOICEOVER = [
  {
    id: "hook",
    lead: 8,
    min: 420, // the pastor's line, the wrong verse and his patient repeat play after it (see Hook in scenes.tsx)
    text: "Every church has had this Sunday.",
  },
  {
    id: "turn",
    lead: 12,
    min: 220,
    text: "This Sunday, Tolu doesn't type. Kairo hears the verse and stages it. She checks it, and clicks once.",
  },
  { id: "follow", lead: 10, min: 150, text: "As the pastor reads on, Kairo follows him to the next verse." },
  { id: "lyrics", lead: 10, min: 170, text: "When the choir goes round the chorus again, one key brings it back." },
  {
    id: "screens",
    lead: 10,
    min: 240,
    text: "The projector, the stage monitor, the livestream. One computer runs them all, each with what it needs.",
  },
  { id: "offline", lead: 10, min: 150, text: "If the internet drops, the Bibles are still right there." },
  {
    id: "audience",
    lead: 10,
    min: 170,
    text: "Questions from the congregation come to the booth, and you choose what's shown.",
  },
  { id: "after", lead: 10, min: 150, text: "When the service ends, the recap goes to your church's dashboard." },
  { id: "for_who", lead: 10, min: 140, text: "Built for the volunteer on her third Sunday." },
  { id: "end", lead: 16, min: 180, text: "Kairo. Every screen in sync. Every verse on cue." },
] as const;

export type SceneId = (typeof VOICEOVER)[number]["id"];
