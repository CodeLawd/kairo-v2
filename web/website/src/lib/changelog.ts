/**
 * What's new in each Kairo release, newest first, written for the people who
 * run Sunday — not the commit log. Add an entry here with every release that
 * changes something a church would notice; purely internal releases can skip it.
 */

/**
 * A headline feature for the in-app "What's New" sheet: a coloured mark, a
 * short title, one or two sentences. `icon` names a mark in the app's
 * What's New sheet (see WHATS_NEW_ICONS there); unknown names fall back.
 */
export type ChangelogHighlight = {
  icon: 'operator' | 'scripture' | 'lyrics' | 'documents' | 'theme' | 'media' | 'screens' | 'cloud' | 'speed' | 'tip'
  title: string
  body: string
}

export type ChangelogEntry = {
  version: string
  /** Release date, YYYY-MM-DD. */
  date: string
  title: string
  notes: string[]
  /**
   * Optional: what the app's "What's New" sheet leads with after this update.
   * Without it the sheet shows `notes` as a list.
   */
  highlights?: ChangelogHighlight[]
}

export const changelog: ChangelogEntry[] = [
  {
    version: '2.4.4',
    date: '2027-01-02',
    title: 'A clearer signal',
    notes: [
      'Every page has been refined, and solid red now means one thing: this is live. The verse or slide your next key press sends is marked “Next”.',
      'Verses say “Sending…” until your screens take them, and “Not sent” if they did not.',
      'Pressing Delete on a song in Lyrics no longer clears what is on screen. Clear and Next are no longer missed when you press them quickly.',
      'Deleting a playlist, deck, prop or timer now asks first.',
      'Start capture works from the moment Kairo opens. If it is ever unavailable, the menu says why.',
      'Kairo uses far less of your computer while a service is paused on the Operator page, and every page fits better in a small window.',
      'More can be done from the keyboard: Tab reaches Bible verses, and Favorite and Remove on songs.',
      'The Focus search shortcut is now ⌘K (Ctrl+K on Windows and Linux). ⌘F still finds a song from any page.',
      '“Take down” and “Take off” are now called “Clear” everywhere.',
    ],
    highlights: [
      { icon: 'operator', title: 'Red means live', body: 'Know what is on screen, and what goes next, at a glance.' },
      { icon: 'screens', title: 'Sent, or not sent', body: 'Each verse tells you when your screens have it.' },
      { icon: 'speed', title: 'Lighter on your computer', body: 'The Operator page rests when your service does.' },
    ],
  },
  {
    version: '2.4.3',
    date: '2027-01-02',
    title: 'Know what comes next',
    notes: [
      'While a song is on screen, a bar under the slides shows what comes next. One key goes to the next slide, sings the section again, or jumps to the chorus or bridge. After a repeated chorus, Next carries on where the song left off.',
      'Back to previous, or Backspace, returns to the lyric slide you were on before. Section letters can be turned off while you practise.',
      'The transition you choose in Lyrics now changes lyrics only. Scripture, backgrounds and messages keep their own, under Looks & transition in Screens.',
      'Verse cards in Bible show your whole theme, with its boxes, backgrounds and text shadow.',
      'Type verses the way you say them: “john 12 1 10, 15 18” opens John 12:1–10 and 15–18. Passages with a gap are named by the verses they hold.',
      'Import songs, themes and playlists from ProPresenter 7 to 21, as well as 22.',
      'Engage cards can be tall or wide and sit left, centre or right. Poll results can stay hidden while people vote.',
      'A new look shows at once on what is already on screen, and the Live monitor keeps its picture with every screen off.',
      'Clearer throughout: red is for what is live, blue shows which list the keyboard controls, and empty pages offer the next step.',
    ],
    highlights: [
      { icon: 'lyrics', title: 'Up next in every song', body: 'Repeat a chorus or jump to the bridge with one key.' },
      { icon: 'scripture', title: 'Verses in your theme', body: 'Bible cards look the way your screens will.' },
      { icon: 'operator', title: 'Easier to read at a glance', body: 'Clearer live signals, selected rows and next steps.' },
    ],
  },
  {
    version: '2.4.2',
    date: '2026-12-31',
    title: 'A transition for every screen',
    notes: [
      'Each screen can now change slides its own way: lyric scroll on the main screen and a plain cut on another, for example. Set it from the transition menu on a song in Lyrics.',
      'The transition menu shows a small moving preview for each screen, using the words of the song you have open.',
      'Lyric scroll now shows three slides at most: the one being sung, the one before and the one after.',
      'Set how long a transition takes with a slider, from 0.1 to 2 seconds.',
    ],
    highlights: [
      { icon: 'screens', title: 'Per-screen transitions', body: 'Give each screen its own way to change slides.' },
      { icon: 'operator', title: 'See it first', body: 'Small moving previews show what each screen will do.' },
      { icon: 'lyrics', title: 'Calmer lyric scroll', body: 'Only the slides just before and after stay in view.' },
    ],
  },
  {
    version: '2.4.1',
    date: '2026-12-25',
    title: 'Lyrics that move with the song',
    notes: [
      'Lyric scroll is a new way to show songs. The words move up the screen as one column, with the lines before and after showing faintly around the ones being sung.',
      'Three more ways for slides to change: Ease in, Slide up and Zoom, alongside Cut and Fade.',
      'Choose how slides change, and how long it takes, from a menu on the song in Lyrics. It is the same setting as Looks & transition in Screens, so it applies to every screen.',
    ],
    highlights: [
      { icon: 'lyrics', title: 'Lyric scroll', body: 'Songs glide up the screen line by line, with the words before and after in view.' },
      { icon: 'screens', title: 'New transitions', body: 'Ease in, Slide up and Zoom join Cut and Fade.' },
      { icon: 'operator', title: 'Change it from Lyrics', body: 'Pick the transition and its length without leaving the song.' },
    ],
  },
  {
    version: '2.4.0',
    date: '2026-12-20',
    title: 'Kairo follows the reading',
    notes: [
      'When the preacher announces a reading, such as “I will start my reading from John 11 and verse 1”, Kairo offers to follow it. Choose Follow and each next verse goes up as the preacher finishes the one before. A plain “John 11:1” still shows just that verse.',
      'While Kairo follows, a bar under the live verse fills as the preacher reads it, so you can see the next verse coming. Stop following or clear the screen at any time.',
      'Kairo now tells reading apart from explaining. A pause to comment on a verse no longer moves the screen on, and “let’s read on” picks up where the reading stopped.',
      'More ways of naming a verse are understood, such as “Chapter 5 of Matthew, verse 3”, “Philemon 6” and “Saint John 3:16”, along with common transcription slips like “Proverb” and “Mathew”.',
      '“Don’t put it on the screen yet, Romans 12:1” now keeps the verse off the screen until the preacher asks for it.',
      'Preloading the verse before or after a detected verse no longer moves your preview.',
    ],
    highlights: [
      { icon: 'scripture', title: 'Follow the reading', body: 'Approve once, and Kairo moves to each verse as the preacher reads it.' },
      { icon: 'operator', title: 'See the next verse coming', body: 'A bar under the live verse fills as it is read, so nothing moves without you seeing it.' },
      { icon: 'tip', title: 'Reading or explaining', body: 'Commentary between verses no longer moves the screen on.' },
    ],
  },
  {
    version: '2.3.2',
    date: '2026-12-18',
    title: 'Bring your ProPresenter library',
    notes: [
      'Import from ProPresenter 22 on the same computer: songs, playlists, themes, backgrounds and videos, timers and messages. Choose what to bring over with File → Import, or during first-time setup. ProPresenter’s own files are never changed.',
      'Add songs to a playlist while you import them, from a file, pasted lyrics, online search or ProPresenter.',
      'Search the slides of an open song or playlist by any words, or by section, such as “chorus”.',
      'Kairo reopens the song and playlist you last had open, and reconnects your Slido event, after a restart.',
    ],
    highlights: [
      { icon: 'documents', title: 'Import from ProPresenter', body: 'Bring over songs, playlists, themes, media, timers and messages, and choose what to leave out.' },
      { icon: 'lyrics', title: 'Search inside a song', body: 'Find a slide by its words while the song or playlist is open.' },
      { icon: 'speed', title: 'Pick up where you left off', body: 'Your last song and your Slido event come back when Kairo opens.' },
    ],
  },
  {
    version: '2.3.1',
    date: '2026-12-18',
    title: 'Every Slido question, and search',
    notes: [
      'Kairo now reads every live question from your Slido event. Before, it stopped at the first 20.',
      'Search your questions in Engage by any words in the question, or by who asked it.',
      'Slido questions show when they were posted, so Recent puts the newest first.',
    ],
  },
  {
    version: '2.3.0',
    date: '2026-12-18',
    title: '1,200 hymns, ready to add',
    notes: [
      'Add all 1,200 hymns of Sacred Songs and Solos to your lyrics library in one step. Kairo offers the book the first time you open Lyrics, and files the hymns in their own library. Skip it and you can add it later from the Lyrics sidebar.',
      'Song search finds a title without its punctuation or accents, so “praise my soul” finds “Praise, my soul, the King of heaven”. Titles that match come first.',
      'Panels, lists and dialogs have a new look with clearer contrast between sections.',
      'Song, scripture and document counts in the sidebar stay up to date, and long song lists use the full height of the page.',
    ],
    highlights: [
      { icon: 'lyrics', title: '1,200 hymns', body: 'Add the whole of Sacred Songs and Solos to your library in one step.' },
      { icon: 'speed', title: 'Better song search', body: 'Find a song by the words you remember, without commas or accents.' },
      { icon: 'theme', title: 'A clearer look', body: 'Sections, lists and dialogs are easier to tell apart.' },
    ],
  },
  {
    version: '2.2.2',
    date: '2026-12-16',
    title: 'Switch screen looks from Companion',
    notes: [
      'Switch audience screen looks from Bitfocus Companion. Text already on air redraws with the new look, and Kairo remembers paired Companion devices after you quit.',
      'Look up a list of verses and ranges in one scripture search, such as Romans 8:1, 5–8, 12.',
      'Turn Media on or off for each screen without changing its background.',
      'If licence activation fails, Kairo tells you why.',
    ],
    highlights: [
      { icon: 'theme', title: 'Switch looks live', body: 'Change an audience screen’s look from Companion and update the text already on air.' },
      { icon: 'scripture', title: 'Search for verse lists', body: 'Enter several verses or ranges from the same chapter in one search.' },
      { icon: 'screens', title: 'Media per screen', body: 'Choose which screens show live media independently of their backgrounds.' },
    ],
  },
  {
    version: '2.2.0',
    date: '2026-12-09',
    title: 'Remote control from Bitfocus Companion',
    notes: [
      'Control Kairo from a Stream Deck through Bitfocus Companion: Next, Previous, Clear all, clear one layer, and play or pause live video. Buttons light up with what is on air.',
      'Turn it on in Settings › Remote Control and pair a device with one Allow click. Kairo is found on the network automatically, and the connection is encrypted.',
      'Next and Previous step whatever is on air: scripture or a lyric wins over a live slide deck. A clicker’s Page Down and Page Up do the same.',
      'Audio settings can listen to one channel of a multi-channel input, such as a Dante or audio-interface channel, instead of mixing them all.',
      'The Prompter can now go to stage displays as well as audience screens.',
      'The Engage page has a tidier Q&A and Polls header.',
    ],
    highlights: [
      { icon: 'operator', title: 'Stream Deck control', body: 'Pair Bitfocus Companion in Settings › Remote Control and run Next, Previous and Clear from your Stream Deck.' },
      { icon: 'tip', title: 'Pick an input channel', body: 'In Audio settings, choose which channel of a multi-channel input Kairo listens to.' },
      { icon: 'screens', title: 'Prompter on any screen', body: 'Send the Prompter to a stage display or an audience screen.' },
    ],
  },
  {
    version: '2.1.2',
    date: '2026-11-28',
    title: 'Imagine finds your key after you sign in',
    notes: [
      'Imagine now picks up the OpenAI key saved on your Kairo account as soon as you sign in, instead of asking for it again.',
      'Signing out removes your Imagine key from that computer, so the next person to sign in there never gets it.',
      'Church owners can revoke the activation key and deactivate every computer in one step, for a key that was shared by mistake.',
    ],
    highlights: [
      { icon: 'cloud', title: 'Imagine follows you, for real', body: 'Sign in on any computer and Imagine uses the OpenAI key saved on your Kairo account.' },
      { icon: 'tip', title: 'Revoke and deactivate', body: 'On the Licence & devices page, revoking the key can also deactivate every computer, for a key that was shared by mistake.' },
    ],
  },
  {
    version: '2.1.1',
    date: '2026-11-28',
    title: 'Imagine on every computer, and Media everywhere',
    notes: [
      'Imagine remembers your OpenAI key on your Kairo account, so it is ready on every computer you sign in on. Disconnecting removes it everywhere.',
      'The Media panel now opens on every page, including Engage, Web, Prompter, Imagine and the Theme Editor.',
      'New activation keys are easier to read and type, like KAIRO-7F3K-Q9PX-M2TD-WC8H-4RNB-ZJ61. Existing keys keep working.',
    ],
    highlights: [
      { icon: 'cloud', title: 'Imagine follows you', body: 'Connect your OpenAI key once and Imagine is ready on every computer you sign in to Kairo on.' },
      { icon: 'media', title: 'Media on every page', body: 'Open the Media panel from Engage, Web, Prompter, Imagine and the Theme Editor too.' },
      { icon: 'tip', title: 'Readable activation keys', body: 'New activation keys look like KAIRO-7F3K-Q9PX-…, so they are easy to read out and type. Existing keys keep working.' },
    ],
  },
  {
    version: '2.1.0',
    date: '2026-11-27',
    title: 'Motion backgrounds and a refreshed app',
    notes: [
      'Imagine can save a picture to Media with motion: slow zoom, drift, pan, light rays, dust, bokeh, haze, or depth (parallax, which makes one more image).',
      'The Media Inspector has a Motion section for images, and its Save button stays in view.',
      'The rail moves Theme and other tools into a More menu, and the account, audio and feedback into an avatar menu.',
      'Screen Themes are now called Looks, under a new Screens menu with Audience and Stage shortcuts.',
      'The Theme Editor adds text, pen drawing and shapes, and Delete removes elements, images and videos.',
      'Dialogs, popovers and workspaces now animate, respecting reduced motion.',
      'Windows: no terminal window on launch, and no false engine-unresponsive warning after sleep.',
    ],
    highlights: [
      { icon: 'media', title: 'Motion backgrounds', body: 'Ask Imagine for a moving background and it makes the picture, then sets it gently in motion with a slow camera move, light rays, dust, bokeh, haze or depth. It plays on screen without video files.' },
      { icon: 'theme', title: 'Motion loops', body: 'Free animated colour loops, drawn by Kairo, sit with the Imagine templates. One click adds one to Media.' },
      { icon: 'tip', title: 'A calmer, livelier app', body: 'A tidier rail with a More menu and an account menu, a Screens menu with Looks, smooth animations throughout, and the Inter typeface.' },
      { icon: 'speed', title: 'Steadier on Windows', body: 'On Windows, Kairo no longer opens a terminal window beside the app, and the engine no longer reports itself unresponsive after the computer sleeps.' },
    ],
  },
  {
    version: '2.0.1',
    date: '2026-11-25',
    title: 'Faster live scripture and a warmer Imagine welcome',
    notes: [
      'Opening Imagine for the first time now introduces what it can create with visual examples, followed by a cleaner OpenAI connection card.',
      'Detected scripture cards in the Operator view are now clickable across the whole card to push directly to the live screen.',
    ],
    highlights: [
      { icon: 'media', title: 'A warmer welcome to Imagine', body: 'Opening Imagine for the first time now shows what it can create before asking you to connect your OpenAI account.' },
      { icon: 'scripture', title: 'One-click live scripture', body: 'Click anywhere on a detected scripture card in the Operator view to send it straight to the live screen.' },
    ],
  },
  {
    version: '2.0.0',
    date: '2026-11-20',
    title: 'Kairo 2.0, rebuilt from the ground up',
    notes: [
      'Imagine: Generate images and slide decks from a prompt, then refine the results in Kairo.',
      'Kairo has been rebuilt as a native app for Mac, Windows and Linux, so it starts faster and stays responsive through a full service.',
      'Slido moderators can now sign in with Google accounts that use 2-Step Verification.',
      'Song quick open has a new look with smoother motion, and lyric section labels take up less space.',
      'The media panel has a cleaner sidebar for your backgrounds and playlists.',
    ],
    highlights: [
      { icon: 'media', title: 'Imagine', body: 'Generate images and slide decks from a prompt, then refine the results in Kairo.' },
      { icon: 'speed', title: 'Rebuilt as a native app', body: 'Kairo 2.0 runs natively on your computer, so it opens quickly and stays smooth during a live service.' },
      { icon: 'cloud', title: 'Slido sign-in that works', body: 'Moderators using Google with 2-Step Verification can now sign in to Slido from Kairo.' },
      { icon: 'media', title: 'A tidier media panel', body: 'Backgrounds and playlists sit in a cleaner, more compact sidebar.' },
    ],
  },
  {
    version: '1.0.33',
    date: '2026-11-08',
    title: 'Better scripture and song search',
    notes: [
      'Scripture detection and presentation have been improved, and song search finds the right song more easily.',
      'Slide pages stay sharp on screen, and the app stays smoother during a live service.',
      'If an update cannot be checked or downloaded, Kairo now shows a short, clear message.',
    ],
  },
  {
    version: '1.0.31',
    date: '2026-11-08',
    title: 'Smoother scripture and transcription',
    notes: [
      'Following a passage aloud is less likely to trigger duplicate scripture suggestions while it is on screen.',
      'Transcription handles interruptions more reliably, with clearer messages when a service cannot start.',
      'Larger slide images can now be imported, and video card output is more reliable.',
    ],
  },
  {
    version: '1.0.30',
    date: '2026-11-07',
    title: 'Slides that look like the original',
    notes: [
      'Documents is now called Slides, and every slide in a deck shows in one grid you can zoom, so you can see what is coming next at a glance.',
      'PowerPoint slides keep every picture, font and effect. If this computer has no PowerPoint or Keynote, Kairo offers a free one-time download that stays inside Kairo and works offline.',
      'A screen you already set up can now be moved onto a video card output such as a DeckLink, without making a new one.',
      'Media cards now show the scaling you picked for each image or video, such as scale to fit.',
    ],
    highlights: [
      { icon: 'documents', title: 'Slides, all in view', body: 'Every slide in a deck shows in one zoomable grid. Click any slide to put it on screen.' },
      { icon: 'documents', title: 'PowerPoint, exactly as designed', body: 'Pictures, fonts and effects come through. Kairo offers a free one-time download when this computer has no PowerPoint or Keynote.' },
      { icon: 'screens', title: 'Move a screen to a video card', body: 'Pick a DeckLink output straight from an existing screen\'s Output menu.' },
    ],
  },
  {
    version: '1.0.29',
    date: '2026-11-07',
    title: 'Trim media and share feedback',
    notes: [
      'Trim a video or audio file to just the part you need with the new timeline in the media inspector, and media overlays and playback behave more reliably.',
      'Send feedback to the Kairo team straight from the workspace sidebar, so you can report a problem or suggest an idea without leaving the app.',
      'After each update, a What\'s New sheet shows you what changed, once, the first time you open Kairo.',
      'Kairo for Mac is now signed and approved by Apple, so it installs and opens without any extra security steps, and the start-up screen now plays a short animation while Kairo loads.',
    ],
    highlights: [
      { icon: 'media', title: 'Trim your media', body: 'Use the new timeline in the media inspector to play just the part of a video or audio file you need.' },
      { icon: 'tip', title: 'Send us feedback', body: 'Use the feedback button in the workspace sidebar to report a problem or share an idea without leaving Kairo.' },
      { icon: 'speed', title: 'Easier Mac install', body: 'Kairo for Mac is now signed and approved by Apple, so it opens without any extra security steps.' },
    ],
  },
  {
    version: '1.0.28',
    date: '2026-11-03',
    title: 'A roomier live preview',
    notes: [
      'The buttons that clear what is on screen now sit in a row under the live preview, so the slide gets the full width of the panel.',
      'When a scripture passage is queued, pick which verse goes up from the row itself, one verse per slide.',
      'Menus and pop-ups, including the audio input picker, are softer and easier to read and tap.',
      'The start-up screen has a fresh look while Kairo loads.',
    ],
    highlights: [
      { icon: 'operator', title: 'A roomier live preview', body: 'The buttons that clear what is on screen now sit in a row under the live preview, so the slide gets the full width of the panel.' },
      { icon: 'scripture', title: 'Pick the verse that goes up', body: 'When a passage is queued, choose which verse goes up right from the row, one verse per slide.' },
      { icon: 'tip', title: 'Softer menus', body: 'Menus and pop-ups, including the audio input picker, are easier to read and tap.' },
    ],
  },
  {
    version: '1.0.27',
    date: '2026-11-03',
    title: 'A simpler workspace',
    notes: [
      'The top bar gives your workspace controls more room, while the sidebar continues to show which section is open.',
      'Refreshed icons throughout Kairo keep familiar navigation and video controls.',
      'Improved sign-in handling prevents an older account check from clearing a newer sign-in.',
    ],
  },
  {
    version: '1.0.26',
    date: '2026-11-02',
    title: 'More control over your live presentation',
    notes: [
      'Show live video full screen, picture-in-picture, or side by side. Position and size the inset, choose its corner style, or adjust the split between video and slides.',
      'Design each countdown with your own text, shapes, images, colours and timer readout. The live preview lets you choose any configured screen, see when it is off, and clear individual layers.',
      'Rename audio tracks, find their files, or move them to the Trash from Kairo. Show your pointer on screens while presenting a web page that follows the preview.',
      'Engage can renew expired access and reconnect. The workspace navigation, presentation controls, scripture tools and download experience have also been refined.',
    ],
  },
  {
    version: '1.0.25',
    date: '2026-11-01',
    title: 'Clearer account recovery',
    notes: [
      'If a saved sign-in expires or is rejected, Kairo now asks you to sign in again instead of incorrectly saying you are offline.',
      'Kairo gives its cloud connection more time to start after an update and avoids overlapping sign-in checks.',
    ],
  },
  {
    version: '1.0.24',
    date: '2026-11-01',
    title: 'Engage loads reliably when the connection changes',
    notes: [
      'Engage uses a backup connection when the usual Kairo address cannot be reached, and shows an offline message instead of loading forever.',
      'Kairo opens without a Bible translation warning when its cloud connection is unavailable; installed translations remain ready.',
    ],
  },
  {
    version: '1.0.23',
    date: '2026-11-01',
    title: 'Questions and polls for your congregation',
    notes: [
      'Create an Engage event ahead of a service and share a join code so people can ask questions and vote in polls.',
      'Review, answer, and show audience questions or poll results on your presentation screens.',
      'Invite moderators to help manage questions, and return to an event later with the same join code.',
      'Screen and settings controls are clearer, with improved confirmation when closing Kairo.',
    ],
  },
  {
    version: '1.0.22',
    date: '2026-11-01',
    title: 'Softer sidebars and clearer passages',
    notes: [
      'Reading a passage in one translation keeps the verses that follow in that translation, and the verse already on screen is no longer suggested again.',
      'Scripture, Lyrics, Documents and Web sidebars now sit on a soft, see-through panel that sets them apart from the page.',
      'Each passage in a scripture playlist opens with a header bar that stays in view while you scroll, and the verse cards are lighter and easier to scan.',
    ],
  },
  {
    version: '1.0.21',
    date: '2026-10-31',
    title: 'A calmer, clearer Kairo',
    notes: [
      'A new neutral grey look, closer to ProPresenter, with clearer Scripture and Lyrics sidebars, easier-to-read scripture cards and a separate panel for each passage in a playlist.',
      'Improved scripture detection finds distinctive quoted verses even when the preacher does not say the book, chapter or verse. It checks available Bible text on your computer first, handles small transcription mistakes, and offers matches for you to review before presenting.',
      'A simpler Theme Editor: add shapes, images and video from a floating bar over the slide, pick layers from a list, and style text from a tidier panel.',
      'Offline Bibles show their download progress, and the Amplified Classic can be installed.',
    ],
  },
  {
    version: '1.0.19',
    date: '2026-10-25',
    title: 'Activate Kairo with one key — no more API keys',
    notes: [
      'Live transcription, scripture lookup and lyric tools now come included. Your church no longer needs its own Deepgram or API.Bible accounts.',
      'Church owners and admins create activation keys on the Licence & devices page and paste one into Kairo to activate each computer. Licences are free for now.',
      'Pick a theme for each screen or feed straight from the toolbar, and set lyric text size even when Fit to box is on.',
      'Scripture detection remembers the book and chapter the preacher is in, so “verse 30 of chapter 19” lands on the right passage.',
    ],
  },
  {
    version: '1.0.18',
    date: '2026-10-24',
    title: 'A smoother way back to your church workspace',
    notes: [
      'Return to your dashboard from the website without signing in again while your session is active.',
      'Export your account data or delete your account from the dashboard’s Account page.',
      'A refreshed desktop palette brings Kairo’s app and website closer together.',
      'Smoother website animations and an updated preview when you share Kairo.',
    ],
  },
  {
    version: '1.0.16',
    date: '2026-10-24',
    title: 'A new home at kairopresenter.com',
    notes: [
      'Kairo now signs in and syncs through kairopresenter.com.',
      'Update to keep your account and cloud features working.',
    ],
  },
  {
    version: '1.0.14',
    date: '2026-10-24',
    title: 'Websites on screen, and crash reports',
    notes: [
      'The new Web page opens a website and puts it on your screens behind the words. Links and scrolling follow on every screen.',
      'If Kairo crashes, a short report is sent while you’re signed in so it can be fixed. Turn it off in Privacy settings.',
      'Windows updates install correctly again.',
      'Smaller touches: your logo in the header in full screen, import cards for documents and sermon notes, and a clearer Import Song dialog.',
    ],
  },
  {
    version: '1.0.12',
    date: '2026-10-24',
    title: 'Capture',
    notes: [
      'On Mac, record any output — a screen, an NDI feed or a video card — to a movie file, with an optional audio input.',
      'H.264, HEVC or ProRes, in 1080p or 720p at up to 60 fps.',
      'The ProPresenter integration is retired: Kairo runs your screens itself.',
    ],
  },
  {
    version: '1.0.11',
    date: '2026-10-17',
    title: 'Steadier video cards',
    notes: [
      'Works with Blackmagic Desktop Video 15.3.1.',
      'The Hardware tab shows which Desktop Video version is installed, with clearer messages when a driver isn’t supported.',
      'Right-click a screen or feed to delete it.',
    ],
  },
  {
    version: '1.0.8',
    date: '2026-10-11',
    title: 'Better ears for Scripture',
    notes: [
      'Catches references said with a pause, like “Zephaniah, three sixteen”.',
      'When “sixteen” is heard as “sixty”, Kairo picks the verse that exists.',
    ],
  },
  {
    version: '1.0.7',
    date: '2026-10-11',
    title: 'Blackmagic video cards',
    notes: [
      'Send any screen to a Blackmagic DeckLink card, in every Mac build.',
      'Lighter, smoother output to video cards and NDI.',
      'A refreshed Screens page.',
    ],
  },
  {
    version: '1.0.5',
    date: '2026-10-10',
    title: 'Overlays that fit',
    notes: [
      'Overlays keep their shape on screens of any size.',
      'Lyric slides are easier to manage.',
    ],
  },
  {
    version: '1.0.4',
    date: '2026-10-09',
    title: 'Mac updates install themselves',
    notes: [
      'Kairo on Mac downloads and installs updates on its own.',
      'A refreshed colour palette across the app.',
    ],
  },
]
