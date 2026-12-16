## Kairo

Control Kairo from your Stream Deck. Buttons light up with what's live in Kairo, including changes made at the Kairo computer, and grey out when Kairo is offline.

Needs Kairo 2.2 or later and Companion 4.3 or later.

### Set up

1. In Kairo, open **Settings › Remote Control** and turn on **Allow remote control**.
2. Click **Pair a device**. Pairing stays open for 2 minutes.
3. In Companion, add the **Kairo** connection and pick your Kairo computer from the list.
4. Kairo asks whether to allow this Companion. Click **Allow**.

You don't type a code or an address. If your computer isn't listed, for example because the network blocks discovery, choose **Manual**. Then enter the Kairo computer's IP address and port 47800 (Kairo shows the port in Settings › Remote Control).

### Security

Kairo and Companion talk over an encrypted connection. When you pair, Companion remembers Kairo's certificate and will only talk to that certificate. If Kairo is reinstalled, its certificate changes. Companion then reports *"Kairo's identity changed"*: tick **Forget pairing and pair again** and pair again.

To stop a Companion from controlling Kairo, click **Revoke** next to it in Kairo's Settings › Remote Control. Its buttons go offline at once.

### Actions

- **Next** and **Previous**: step whatever is on air. Text wins: if scripture or a lyric is on air over a live slide deck, they step the text, not the deck. A clicker's Page Down and Page Up do the same in Kairo.
- **Clear all**: the same as Clear All in Kairo.
- **Clear a layer**: takes down slide text, background, audio, messages, props or video. Clearing slide text keeps the background up.
- **Play or pause live video**: play, pause or toggle the video on air.
- **Switch look**: gives one screen, or all of them, a theme you saved in Kairo, as the Looks button does. Scripture and lyrics looks are separate, so switching one leaves the other alone. Needs a Kairo version newer than 2.2.1.

### Feedbacks

- **A layer is on air**: lit while that layer has something on screen.
- **Next and Previous step this**: lit while Next and Previous would step scripture, lyrics or slides.
- **Live video is paused**.
- **A look is in use**: lit while the chosen screen uses that look. For all screens, lit only when every screen uses it.
- **Kairo is offline**: greys the button while Companion can't reach Kairo.
- **Kairo is connected**.

### Variables

- `$(kairo:connection)`: `ok`, `offline` or `pairing`.
- `$(kairo:text_on_air)`: `true` while slide text is on air.
- `$(kairo:slide_reference)`: what the slide text shows, such as `John 3:16`.
- `$(kairo:navigation_source)`: `scripture`, `lyrics`, `document` or `none`.
- `$(kairo:document_page)` and `$(kairo:document_count)`: where the live slide deck is.
- `$(kairo:media_paused)`: `true` while live video is paused.

### Presets

Under **Control**: Previous, Next, Clear all and Play/Pause (amber while paused).

Under **Looks**: one button per look saved in Kairo, for all screens. To change only one screen, edit the button's action and feedback and choose the screen.

Under **Clear**: one button per layer. Each lights red while that layer is on air and greys out when Kairo is offline.
