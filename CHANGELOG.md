# Changelog

Each release gets a section headed `## Foyer X.Y.Z`. The Release workflow publishes that section as the GitHub release notes, so write it before you run the workflow.

## Foyer 0.42.1

**When it ends** (Windows, Android and Linux)
- **The player shows when the film or episode will end**, beside the time: "28:00 / 47:29 · Ends at 9:42pm". It moves later while you are paused, and changes when you skip or play at another speed. On a narrow phone it goes under the time. Live TV has no end, so it shows none.
- The end time on film and episode pages stays right while the page is open, and follows the *24-hour clock* setting too. It was always 24-hour.

**Videos that keep stopping** (Windows, Android and Linux)
- **Foyer now also notices this on Auto**, when Auto is playing the original. It offers *Lower the quality*. After that, Auto stays careful for an hour, as after switching from original quality.
- **On phones and tablets the offer no longer covers the big −10 and pause buttons** (Android). They move out of its way and go on working.
- Nothing is offered for a video that is already smaller than the lowest quality, as that would change nothing.

**Accessibility**
- The end time follows the system text size, and screen readers read it.

## Foyer 0.42.0

**Sign in with your phone** (Windows, Android and Linux)
- **The sign-in screen shows a QR code.** Scan it with your phone, type your server and sign-in there, and Foyer signs in by itself. It works for Emby, Jellyfin, Plex and Emby Connect, and can set up Seerr requests at the same time, with the same login or a different one. If something is wrong, the phone says what, and you can correct it there.
- On TVs, computers and tablets the code is beside the form. On a phone held upright, *Sign in with a QR code* shows it, for scanning with another phone.
- If you run the web page yourself, it can fill in your server's requests site, so people only enter the server (see `setup-page/README.md`).
- What you type is encrypted on the phone and only the Foyer showing the code can open it. The web page in between can't read it and stores no information. A code works for 10 minutes and for one phone.
- The address can be typed without https:// or a port: Foyer tries the secure address first.

**Videos that keep stopping** (Windows, Android and Linux)
- **Foyer offers to switch to Auto when a video keeps stopping to load** at original quality: after three stops, or 20 seconds in all, within 5 minutes. The offer is at the bottom right, with *Switch to Auto* already selected: press Enter, or Select on a remote. *No thanks* keeps things as they are, and Foyer asks again only if you stop and play it again, or play something else.
- After switching, Auto picks a lower quality for that video even if the speed test looks fine, and is as careful with others for the next hour. The setting stays on Auto until you change it in the quality menu.
- Loading at the start or after jumping doesn't count. Downloads and live TV never ask.

**TV layout** (Android TV and Google TV, and Windows and Linux with TV mode on)
- **A "Now playing" strip under the top bar while a video is in the mini player.** Select it to go back to the player, instead of going down to the mini player's buttons. On pages with the top bar, that is Back, Down, Select from wherever you are. On a film or series page, go up to the top.
- **TVs no longer show the screenshot button in the player** (Android TV). Phones, tablets and computers keep it, TV mode on a computer included.
- **Scrolling with the wheel no longer fights you in TV mode** (Windows and Linux with TV mode on, and Android TV with a mouse or touchpad). The highlight jumped along while you scrolled, and at the top it pulled the page back down. It now waits until the page is still, and picks something you can see.
- **TV mode no longer shows the pin button in the player** (Windows and Linux): it is always full screen, so there is nothing to keep it on top of.

**Settings** (Windows, Android and Linux)
- *Extensive debug logging* is now **Advanced logging**, and the remote control status is only shown while it is on.

**Accessibility**
- The strip has a label for screen readers, shows the focus ring and works with a remote, a controller, the keyboard and a mouse.
- The offer to switch to Auto has labels for screen readers, 44 px buttons and a clear outline on the selected one, and goes away after 30 seconds without changing anything. The quality menu does the same at any time.
- The QR code has a label for screen readers, and signing in without it works as before. The phone page works with a screen reader and large text, and has large buttons and clear contrast.

## Foyer 0.41.4

**Remote control from the server** (Windows, Android and Linux, with Emby and Jellyfin)
- **Pause, Stop and the other buttons work on the server's dashboard again if Foyer has the server's address as http:// and the server moves it to https://**, as Caddy and other reverse proxies do. Browsing and playing followed the move, but the connection behind the buttons did not. Devices signed in with an https:// address were not affected.

## Foyer 0.41.3

**Home banner** (Windows, Android and Linux)
- **The banner fades from one title to the next** instead of switching at once, and a picture that is still loading fades in when it arrives.

**Fixes** (Windows, Android and Linux)
- **TV mode no longer jumps back to the top while you scroll** (Windows and Linux with TV mode on, and Android TV with a mouse or touchpad). When the selected button went away, because the top bar hid or a list was refreshed, Foyer scrolled to another one. It now stays where you are. The Server page, which refreshes every 5 seconds, also keeps your place in its lists.
- **One tap or click on an episode opens it.** In a season's list of episodes the first press only put an outline around the row, so it often took several to open one. Remotes, controllers and keyboards were not affected.

**Accessibility**
- With the system's reduced-motion setting on, the banner still changes without a fade, and only when you change it.
- With a remote, the selected task on the Server page stays selected when the page refreshes.

## Foyer 0.41.2

**Player**
- **The controls hide by themselves again after a menu** (Windows, Android and Linux). Closing Quality, Audio, Subtitles or Picture without choosing anything, such as with Back on a remote, left the controls on screen for good.
- **TVs no longer show Cast, mute or the volume slider** (Android TV): the TV's own remote does the volume. Phones, tablets and computers keep them, TV mode on a computer included.

**Remote control from the server** (Windows, Android and Linux, with Emby and Jellyfin)
- **Settings > Advanced shows how that connection is doing**: whether Foyer is connected, and what the server says about this device. It is there to find out why the dashboard's Pause and Stop buttons are missing on some Android devices, which this version may not fix.
- If the server says this device can't be controlled, Foyer tells it again what it can do.

**Accessibility**
- The player's mute button now has a name for screen readers.

## Foyer 0.41.1

**Fixes** (Windows, Android and Linux, with Emby and Jellyfin)
- **Pause, Stop and the other remote-control buttons could be missing for Foyer on the server's dashboard**, while everything else worked. The buttons need a connection that Foyer keeps open, and that connection tried only the first of the server's addresses. If that one led nowhere from where you are, it never got through. It now moves on to the next address after a moment.
- If the server doesn't take Foyer's list of what it can do, for example while it is starting up, Foyer tries again instead of leaving the buttons off.
- After a phone or laptop has been asleep, Foyer reconnects sooner.
- If a device shows up twice on the dashboard, sign out of Foyer there and sign in again. That happens to sign-ins from around version 0.21, when Foyer had another name.

## Foyer 0.41.0

**Shuffle a series or a season** (Windows, Android and Linux)
- **A Shuffle button on every series and season page**, beside Play. On a series it plays episodes at random from all seasons (specials stay out). On a season it plays that season at random.
- Every episode plays once. **Next, Previous, "Play next" and autoplay follow the shuffled order**, and the next episode's name shows as usual. It ends when you close the player or start something else, or when every episode has played.
- It follows your autoplay setting: with autoplay off, press Next for another. A title you added with "Play next" plays first, and then the shuffle carries on.
- "Still watching?" still stops autoplay after 5 episodes in a row. Press Shuffle to start a new random order.
- Shuffle needs your server, so the button is off while you are offline. Casting to a TV carries on in the normal order.

**Fixes**
- **TV mode closed Foyer as soon as you scrolled with the mouse wheel** (Windows and Linux). The same could happen on an Android TV with a mouse or touchpad. Remotes, controllers and arrow keys were not affected.
- **A series or film page would not scroll all the way back up with a remote** (Android TV, TV mode, and controllers on Windows and Linux). It stopped at the first button, with the title still off the top. Reaching the first row now shows the top of the page.
- **Moving a row in Settings > Library > Home screen jumped back to the Playback settings** (Android TV and TV mode). You now stay where you are, and the remote follows the row so you can move it again. The same goes for anything else that disappears when you select it, such as unhiding a title.

**The server shows each device's own name** (Android)
- Phones, tablets and TVs appear on your server's dashboard by maker and model, such as "samsung-SM-S921B" or "Google-Chromecast". They all used to be called "Emby Theater". Windows and Linux already used the computer's name. The app itself still identifies as Emby Theater, which the server needs for remote control.
- With a Plex server, Android and Linux devices no longer appear as "Windows PC".

**Accessibility**
- The Shuffle button has a text label, shows the focus ring and works with a remote, a controller, the keyboard and touch.
- With a remote, the name at the top of a page can be reached again, and the focus no longer jumps to other settings when a row moves.

## Foyer 0.40.0

**A layout made for TVs** (Android TV and Google TV, and Windows and Linux with TV mode on)
- **A bar along the top replaces the side menu**: Search, Home, your TV shows and films, Favourites, Requests, then More for other libraries, Live TV and the server. It scrolls away with the page. **Back** goes to it from anywhere on a page, and Back again leaves Foyer.
- **More fits on the screen.** Six posters side by side instead of three, on Home and in lists. Choose 5, 6 or 7 in **Settings > Appearance > Posters across**, which replaces Poster size there. The Home banner is shorter, so the first row shows below it.
- **The remote goes where you expect.** Down enters a row at its first poster, or at the one you were last on. The Home banner no longer holds on to the remote: Up is the bar, Down is the first row.
- **Library and Favourites pages have one Filter button** instead of a search box, two lists and a strip of letters. Search is in the bar.
- **Settings has its categories down the left** and the options beside them. Right goes into the options and Left comes back. The whole row you are on lights up.

**TV mode on a computer** (Windows and Linux)
- **Settings > Appearance > TV mode** gives a computer connected to a TV the same layout, full screen and at TV size. It works with a remote, a controller, the arrow keys or a mouse. F11 leaves full screen, and Foyer opens in TV mode until you switch it off. It is off to begin with.
- Downloads still work in TV mode. They are under More.

**No downloads on TVs** (Android TV and Google TV)
- TVs and streaming sticks have very little storage, so downloading is gone there, including smart downloads. If a TV still has old downloads, watch or delete them in **Settings > Playback**.

**Episodes come before the cast** (Windows, Linux and Android)
- A season's page lists its episodes first, with the cast and "More like this" underneath. A series lists its seasons first in the same way, and an episode's page shows the rest of the season above the cast.

Otherwise phones and tablets keep their layout.

**Accessibility** (the TV layout)
- Every button in the bar, the Filter panel and the list of settings categories is at least 44 px high, has a visible focus ring and has a name for screen readers, including the buttons that show only an icon.
- The bar and the Filter panel appear without sliding, whatever the reduced-motion setting.

## Foyer 0.39.0

**When the next episode airs** (Windows, Linux and Android)
- The pages of a series, its seasons and its episodes always show when the next episode is due, in your own time. When that is a different day where the show is made, the original date is there too: "Tue 5 Jan at 02:00, in 3 days", "Airs Mon 4 Jan in the United States".
- Some streaming services only announce a day. Foyer then says which country's date it is instead of guessing a time.
- A series with nothing scheduled says so, and one that is over says it has ended.
- The dates come from TVmaze (tvmaze.com). To look one up, Foyer sends TVmaze the series' public ID or its name, and no account or server details. Like any website, it sees your internet address. Switch it off in **Settings > Library > Next episode dates**.

**Accessibility**
- The date is plain text at AA contrast, follows the system text size and wraps on narrow screens.

## Foyer 0.38.4

**Favourites in two sections** (Windows, Linux and Android)
- The TV and Movies tabs now list watched titles first, under **Watched**, and the rest below, under **Unwatched**. Each section keeps the same order as before.

**Use the exact colour** (Windows, Linux and Android)
- Foyer softens the accent colour to suit the theme, so a deep blue came out paler than the one picked. Turn on **Settings > Appearance > Use the exact colour** and ticks, buttons, switches and progress bars match it exactly. It is off to begin with, so nothing changes unless you want it to.

**Fixes**
- **"Play next" needed several presses** (Android phones and foldables, and narrow windows on Windows and Linux). While the player's controls were showing, their bar lay invisibly over the "Play next", "Keep watching" and "Skip intro" buttons and took the taps. The buttons now sit above the bar at every size.
- **"Keep watching" lay over the +30 button** on a phone held sideways. The +30 button now steps aside while the two would overlap; double-tapping the right of the picture still skips.
- **Next looked as if it did nothing** (Windows, Linux and Android). After pressing Next or "Play next", the old episode could stay on screen until the new one opened, so it was easy to press again and skip one too many. The new title and "Loading…" now show straight away and stay until it starts.
- **The controls no longer vanish the moment a slow video starts** (Windows, Linux and Android). They stay for three seconds after the picture appears.

**Accessibility**
- "Play next", "Keep watching" and "Skip intro" keep their full 44 px touch height while the controls are showing.
- With the exact colour on, small text, icons and focus rings use the nearest shade that is readable (4.5:1), and the text on buttons and ticks turns black or white to suit. A very dark or very pale colour can make switches and progress bars harder to see, and the setting says so.
- The Favourites headings are read out by screen readers, with how many titles each has.

## Foyer 0.38.3

**Fixes**
- **A big gap under "More from this season"** (Windows, Linux and Android). On an episode with no description or cast, the episodes were pushed to the bottom of the window, far below their heading. They now sit right under it. The same gap could appear on any short film, series or season page.

## Foyer 0.38.2

**Fixes**
- **Android: black boxes behind icons.** With a video open in the mini player, icons had black boxes behind them and shadows were solid black. This came with 0.38.0's mini player on Android. Windows and Linux were not affected.
- **Queued titles carry on where you left off** (Windows, Linux and Android). They used to start from the beginning, which lost your place in anything half watched. Titles you haven't started, and the next episode of a series, still start from the beginning.

**Play next in episode lists** (Windows, Linux and Android)
- While something plays in the mini player, each episode in a season's list has its own Play next button beside Play. It is filled in while the episode is queued; press it again to take the episode out.

**Accessibility**
- Both buttons on an episode's row are 44 px on every platform, and screen readers say which episode they are for. Before, Play was announced as "Play or pause".
- An episode's title and its watched tick no longer run underneath its Play button.

## Foyer 0.38.0

The mini player comes to Android, titles can be queued to play next, and leaving Foyer during a video no longer loses the picture.

**Mini player on Android** (phones, tablets and TV; Windows and Linux already had it)
- The new shrink button at the top of the player keeps the video going in a small player while you browse. Tap it to go back to the full video.
- **Phones and tablets:** a bar above the navigation, with the picture, the title, what plays next, pause and close.
- **TV:** a small picture in the corner with its buttons below, all reachable with the remote. Back on a main page returns to the video.
- Back now moves through the pages while the mini player is open, on every platform. Before, it did nothing.

**Play next** (Windows, Linux and Android)
- While something plays in the mini player, films and episodes offer **Play next** on their page and in their poster's menu. Queue the second film while you watch the first.
- Add more and they play in the order you added them. Choose a queued title again to take it out.
- Queued titles come before the next episode, and play even with autoplay off. The player's Next button goes to them too. Closing the player, or starting something else, clears the queue.

**Fixes**
- **Android: black screen after leaving Foyer during a video.** Coming back showed black (with sound if it was playing, and also if it was paused). The picture now returns where it was.
- **Android: Home sometimes didn't start picture-in-picture.** Using the player's own picture-in-picture button switched it off for the rest of the video.
- **Android: sound carrying on with no picture.** If you leave Foyer without picture-in-picture (Android 11 and older, or it is switched off for Foyer) or lock the screen, the video now pauses. Play on the notification or a headset still starts the sound again.

**Accessibility**
- The mini player's buttons are at least 44 px, always visible with touch or a remote, show a focus ring, and are named for screen readers. On Windows and Linux its small buttons grew from 32 to 44 px.
- On an upright phone the player's title has its own line instead of being cut short by the buttons.

## Foyer 0.37.1

Fixes for the menus, on Windows, Linux and Android (phones, tablets and TV).

- **Downloads work again from the menus.** "Download as file" and "Download for offline play" failed with "404 Not Found", because the menu forgot which title it was for as it closed.
- **Other rows of those menus did nothing** since 0.36.3, for the same reason, and work again. On a poster's menu: play or resume, mark watched, favourites, add to playlist and remove from Continue Watching. In Options on a title's page: notify me of new episodes, hide, remove from Continue Watching and report a problem.
- **Accessibility:** with a TV remote, controller or keyboard, Options now opens with its first row selected. Before, the first press did nothing and Back did not close it.

## Foyer 0.37.0

Foyer dresses up for UK holidays, all year round. Everything here applies to Windows, Linux and Android (phones, tablets and TV).

**Seasonal effects**: each holiday changes the handle of the seek bar and the logo, and most have something drifting behind Home.
- **New Year** (31 December and 1 January): a party popper, the O of the logo is a clock that tells the time, and fireworks (again at midnight).
- **Burns Night**: a haggis, a tam o' shanter and thistledown.
- **Valentine's Day**: hearts.
- **Pancake Day**: a pancake that flips when you drag it, and a frying pan.
- **St David's, St Patrick's, St George's and St Andrew's Days**: a daffodil, a shamrock, a dragon and a thistle.
- **Mother's Day**: flowers and petals. **Father's Day**: a mug of tea and a flat cap.
- **April Fools' Day**: something is wrong with the logo. Until noon, of course.
- **Easter** (Good Friday to Easter Monday): a painted egg, bunny ears and blossom.
- **Early May bank holiday**: a rosette, bunting and ribbons.
- **August bank holiday weekend**: an ice cream and sunglasses, or an umbrella when it drizzles.
- **Halloween** (24 to 31 October): a pumpkin, a skeleton climbing out of the logo, bats and mist.
- **Bonfire Night** (4 to 6 November): a sparkler, a rocket, fireworks and embers.
- **Movember** (the rest of November): a moustache that grows as the month goes on.
- **Remembrance** (11 November and Remembrance Sunday): one still poppy, and nothing else.
- **Christmas** (1 December to 5 January): a sleigh, a Santa hat, fairy lights and snow.

**How they behave**
- The handle shows whenever the player's controls do, and on the Cast controls too.
- What moves on Home sits behind text and posters, lasts 20 seconds each time you open Home, and never runs while something plays, to spare batteries and slower TVs.
- **To turn it off: Settings > Appearance > Seasonal effects.** The switch only appears during a holiday, and your choice is remembered for all of them.
- The dates come from your device's clock, so nothing is downloaded.

**Accessibility**
- When the system asks for reduced motion, nothing moves on Home, the fairy lights stay still and the handles turn without animation.
- The decorations take no taps or remote focus, and screen readers skip them. The new switch works with a keyboard, controller and TV remote, and follows the system text size.

## Foyer 0.36.6

**Home** (Windows, Linux and Android, including TV)
- **The Emby banner text now appears.** 0.36.5 looked for it in the wrong place on the server, so it never showed. It needs Emby 4.10 or later, and every user sees it, not only administrators.

## Foyer 0.36.5

The next episode starts loading sooner, the navigation buttons take you back to the top, and Home shows your Emby server's banner message. Everything here applies to Windows, Linux and Android (phones, tablets and TV).

**Next episode**
- **Foyer starts loading the next episode earlier**: 3 minutes before the end, instead of about a minute and a half. Episodes that finish with an "on the next episode" preview are often left before the old point, so the next one wasn't ready.
- **New setting: Settings > Playback > Preload the next episode.** Choose 30 seconds, 1, 2, 3 or 4 minutes before the end. It starts sooner by itself when the credits or the "Play next" prompt come earlier, and never in the first half of a very short video.
- As before, this needs original quality, and it loads no more of the episode than it did.

**Home**
- **The banner text an Emby administrator sets** (in the server's Settings > General, Emby 4.10 or later) now appears on Home, between the large banner and the first row. Nothing shows when it is empty. Formatting is shown as plain text. A banner that only recommends downloading Foyer is left out, as you already have it. Jellyfin and Plex have no such setting, so nothing changes there.

**Navigation**
- **Pressing the button of the page you are on scrolls it back to the top**, in the bottom bar, the menu and the sidebar. When the page is at the top already, the button works as it did.

**Accessibility**
- The server's message wraps, follows the system text size and can be read by screen readers.
- The scroll to the top jumps straight there when the system asks for reduced motion. The new setting works with a keyboard, controller and TV remote, and follows the system text size.

## Foyer 0.36.4

A size setting for the whole app, and keyboard suggestions on Android.

**Interface size** (Windows, Linux and Android, including TV)
- **Settings > Appearance > Interface size** scales everything together: text, buttons, the navigation bar, search boxes, menus, the player's controls and posters. Choose 75%, 85%, 100%, 110% or 125%. It applies at once and is remembered.
- It works on top of your system's display scale, and stays put when you move the window to another monitor. The window itself and the picture-in-picture window keep their size.
- On phones, enlarging stops where the buttons would no longer fit the width of the screen, so a small phone may show little difference between the two larger sizes.
- **Poster size** is still there, for posters alone. On a phone held upright, library pages always show three posters across, whatever the size.

**Keyboard suggestions** (Android)
- **The suggestion and autocorrect bar now appears** above the keyboard (such as SwiftKey). Foyer's text fields were telling the keyboard to hide it.
- Search-as-you-type and buttons such as Save see the word you are still typing, before you press space.
- Server addresses, user names, colour codes and numbers ask the keyboard not to suggest, correct or capitalise. Passwords and PINs are unchanged.
- Windows and Linux have no on-screen keyboard bar, so nothing changes there.

**Accessibility**
- Interface size can be used with a keyboard, controller or TV remote, and adds to the system text size. At 100% and above, touch targets keep their full 44 px; the two smaller sizes make them smaller, by your choice.
- Settings on narrow screens: long titles wrap instead of being cut off, and drop-down lists stay inside their card.

## Foyer 0.36.3

Faster playback, above all from one episode to the next, and library pages that work properly with a controller or remote. Everything here applies to Windows, Linux and Android (phones, tablets and TV) unless it says otherwise.

**Faster playback**
- **The next episode is ready before you ask for it.** Shortly before the "Play next" prompt, Foyer fetches the start of the next episode into memory (about 20 seconds of it: 8 to 64 MB, at most 24 MB on Android), so it opens without waiting for a distant server. It is dropped if you stop watching. This needs original quality: a converted stream is made by the server as it plays and can't be fetched early.
- **No pause between episodes for progress reports.** Foyer used to wait up to two seconds for the server to confirm where the last episode ended. That now happens in the background, still in the right order.
- **The episode list is ready in advance**, when you open an episode or series and again before the next one starts, instead of being fetched while you wait.
- **Play on a title's page starts sooner**: details the page has just loaded are not fetched a second time.

**Library pages**
- **Going back returns to where you were**, even after Load more. Only the first 120 titles used to be reloaded, which lost your place. Genre pages do the same.
- **Search inside a library** (Emby and Jellyfin) now asks the server to look through the whole library; before, the search text could be ignored. It also waits for a pause in your typing instead of sending a request for every letter.
- A new sort, genre, letter or search starts at the top of the list.
- **Phones**: the number of titles was cut off at the edge of the screen. It now sits beside the page title, and the sort and genre lists share the full width.
- **Windows and Linux**: the arrows of the A-Z bar sit on the bar instead of half above it.

**Controllers and TV remotes**
- **Load more** moves on to the first new title. Pressing Down used to jump back to the top of the list.
- **A-Z letters always respond.** The focus could land on a scroll arrow lying over a letter, so Select only scrolled the bar (Windows and Linux).
- **Sort, genre and every other drop-down list** open on the current choice; the arrows move, Select picks and Back closes. On TV, Select used to step blindly to the next choice.
- **Going back** puts the focus on the title you had opened.
- A poster's menu and the Options menu close once you choose something, and start on their first row.
- With a controller, the player's menus start with a row focused and a title's page starts on Play, as they already did on TV.

**Accessibility**
- Drop-down lists can be used entirely from the keyboard, a controller or a remote, with a visible focus ring.
- Touch screens: text fields, the A-Z letters and the Favourites tabs are now 44 px high.

## Foyer 0.36.2

A fix for scrolling on phones.

- **Android (phones)**: Favourites, library pages, Requests and Alerts could be pulled down to refresh but not scrolled down with a finger. The cause was a height setting that let a short page be pulled; it made every page only one pixel taller than the screen. It is replaced by one that follows the page's real height. This was in 0.36.0 and the betas from 17 on.
- **Android (phones)**: on Favourites and library pages the title, tabs, search box, sort and letter bar scroll with the posters, so a swipe starting there scrolls the page too. Windows, Linux, tablets and TV keep the fixed header.
- Windows and Linux: the same page-height fix applies; nothing else changes.

## Foyer 0.36.0

A redesign, shared by every platform, plus pull to refresh, haptics and several fixes.

**New look (Windows, Android, Linux)**
- A quieter, more upmarket "Maison" design: warm near-black (or ivory) surfaces carrying a faint tint of your accent, Inter type, hairline borders, flat matte bars, square corners and spaced-capital page titles and section headings in the accent colour. The accent you pick now tints surfaces, borders and text throughout, not only the highlights. The accent picker has ten curated colours plus a custom picker. Sign-in, Settings, the title pages, the player and every list page share the new styling.
- **Home** opens with a carousel of up to five slides (Continue Watching, Next Up, then newly added titles, in the order of your rows) that you can swipe, step with the dots or arrows (Windows, Linux, TV), or leave to advance by itself.
- **Phones**: a flat docked bottom bar with a Home, Search, Favourites, Alerts and More tab; More opens a full-page menu. A tapped tab is shown as selected straight away. Posters sit three across in portrait. Title pages have a full-width banner with a floating Back button. The player has a brass play button with -10 and +30 skips.
- **Windows and Linux**: a flat docked sidebar with the FOYER wordmark; Home gets the same carousel.

**Pull to refresh (touch screens: Android, and touch screens on Windows and Linux)**
- Pull any of Home, Library, Favourites, Alerts or Requests down and the whole page moves with you, uncovering the FOYER wordmark and PULL TO REFRESH, RELEASE, REFRESHING and the result (N NEW, UP TO DATE). On Home, an "N NEW" pill offers new titles found by a background refresh.
- **Windows and Linux with a keyboard**: F5 or Ctrl+R does the same refresh (and on Android with a keyboard).

**Android**
- **Beta channel**: pre-release builds install beside Foyer as "Foyer Beta" and never offer the release as an update.
- **Haptics**: ticks on tabs, switches, the Back button, chips, drop-downs, carousel swipes, double-tap skips and long-presses; a firmer tap when a pull completes. Settings > Appearance > Haptic feedback turns it off. No new permission. Windows and Linux have no haptics.
- **Display cutouts (notches)**: the app draws around a camera cut-out instead of leaving a black strip.
- **Touch scrolling** was reworked: quick flicks glide, slightly diagonal swipes scroll the page, and sideways rows no longer get hijacked by the page.
- Crash reports are written into the logs (Settings > Advanced > Export logs).

**Accessibility**
- Contrast meets WCAG AA in both themes for every accent preset and custom colour (the light theme darkens yellow, green and cyan accents; outlines are at least 3:1), icon-only buttons have screen-reader labels, touch targets are at least 44 px, focus rings show for keyboard and D-pad, buttons and chips follow the system text size up to 125% (the bottom bar up to 115%; other text follows it fully), and all of Foyer's own animation (carousel auto-advance, slides, fades, the pull panel) follows the system's reduce-motion setting.

**Features**
- **Downloads**: smart downloads keep the next 1, 3 or 5 unwatched episodes of series you keep offline; optional deletion of watched downloads; an offline storage limit; pause and resume; retry for failed downloads.
- **Casting**: DLNA / UPnP TVs and speakers appear beside Chromecasts and apps signed in to your server (choose Original quality for TVs that cannot transcode).
- **Search**: a clear button, and your recent searches narrow into suggestions as you type.
- **Next Up** now looks at up to 60 shows (it showed only 16), so a series you have finished no longer goes missing when a new episode arrives.

**Fixes**
- Favourites, the Library and every other page open with their header straight away; the Server page's buttons stack on a phone instead of running off the card; the More menu no longer closes when you tap empty space on a phone; light-theme text over the Home carousel is readable.

## Foyer 0.36.0-beta.20

Beta, all platforms.

- **Favourites** (phones): the bottom bar's Favourites tab shows as selected, with its accent bar, the moment you tap it (the TV and Movies sub-tabs now appear straight away too), not after your favourites have loaded.
- **Fix, More menu (phones)**: tapping or swiping on an empty part of the menu (the space under the Libraries list, the gaps between rows) closed the menu. That close-on-outside-tap only makes sense for the tablet and desktop rail; the phone menu is a whole page, so it no longer has it and absorbs touches on its own background.
- Housekeeping: removed unused theme values and four unused icons. No behaviour change.

## Foyer 0.36.0-beta.19

Beta, all platforms.

- **Fix, light theme**: the Home carousel's title, label, progress bar and dots were dark on its dark picture fade and unreadable; they are now always light (and the accent is its bright version) over the picture, in either theme.
- **Fix, pull to refresh**: touching the page while it was springing back from a pull froze it part-way down, so the panel kept saying PULL TO REFRESH; the page now carries on springing back. Changing page in the middle of a pull also can no longer leave the pull stuck.

## Foyer 0.36.0-beta.18

Beta, all platforms.

- **Fix**: pulling to refresh on Home no longer shows a stray Back button over the header.
- **Accessibility, light theme**: the accent is darkened for yellow, green and cyan hues so accent text and white-on-accent buttons reach 4.5:1 for all ten presets and any custom colour (they were 2.6:1 to 3.8:1 for gold, teal, green and olive). The dark theme already passed for every preset (6.6:1 or better).
- **Accessibility, text size**: buttons, chips and drop-down labels follow the system text size up to 125%, and the bottom bar's labels up to 115%, so rows of them still fit a phone at the largest settings (before, "Favourites" was cut off and the Clear all button left the screen at 150%). Body text still follows the full system size.
- The PRESETS and CUSTOM labels in the accent picker match the other section headings.

## Foyer 0.36.0-beta.17

Beta, all platforms (haptics are Android only).

- **Pull to refresh** works again on Alerts, Requests (Discover) and short Library pages: they are now always a little taller than the screen, so there is something to pull.
- **Haptics**: a tick on the Back button, letter chips, Favourites tabs, drop-down choices, swiping the Home carousel and double-tap skipping in the player (never on the carousel's own auto-advance).
- **Consistency**: every page title uses the same style and margins (Settings now matches the rest); section labels in Manage alerts and Requests are the same spaced accent capitals as headings everywhere; the sidebar's LIBRARIES label matches the phone menu; the round scroll arrows no longer show on touch screens, where you swipe.

## Foyer 0.36.0-beta.16

Beta, all platforms.

- **Pull to refresh**: the panel now opens at the very top of the page, above the Back button, and the Back button rides down with the page.
- **Bottom bar**: a tab you tap is shown as selected (accent bar, label) straight away, and the page follows on the next frame, instead of the bar waiting for the page to load. Previously a slow page change made it look as if the tap had been missed.

## Foyer 0.36.0-beta.15

Beta, all platforms.

- **Pull to refresh on Favourites and the Library**: the panel now opens above the whole page (title, tabs, search and letters ride down with the posters) instead of between the header and the posters.
- **Fix**: pull to refresh was also active on other scrolling areas of those pages (the More menu's Libraries list, the sideways rows, the letter bar), which left a gap in the Libraries list, made it scroll when it did not need to and could fire a refresh from the wrong place. It now belongs only to the page's own vertical scroll, and is off while the More menu or the player is open.

## Foyer 0.36.0-beta.14

Beta, all platforms.

- **Pull to refresh**: the panel's text no longer collides with the Home header while you pull; it is now anchored to the edge of the uncovered area and slides in from above.
- A crash also writes `crash.log` (with a backtrace) into the logs, so Settings > Advanced > Export logs includes it.

## Foyer 0.36.0-beta.13

Beta, all platforms.

- A crash now also writes `crash.log` (with a backtrace) into the logs, so Settings > Advanced > Export logs includes it. This build is to catch the crash after a pull to refresh; no other changes.

## Foyer 0.36.0-beta.12

Beta, all platforms (anything platform-specific is marked).

- **Pull to refresh** on Home, the Library grid, Alerts and Requests (Discover): drag the page down and the whole page moves with your finger, uncovering the FOYER wordmark, a line that draws across and the words PULL TO REFRESH, then RELEASE past the threshold. On release the page rests lower while REFRESHING shows, then reads the result (N NEW, UP TO DATE or COULD NOT REFRESH) and settles back. Works with touch on Android and touchscreens on Windows and Linux; with a mouse there is no pull gesture (the server is still polled automatically). Reduce-motion shortens the settle to instant.
- **Haptics** (Android only; Windows and Linux do nothing): a light tick on tab changes, the bottom bar, switches and settings tabs, a firmer tap when a pull passes the threshold or finishes with new items, and a long press on a poster. Settings > Appearance > Haptic feedback turns it off; it also follows Android's own touch-feedback setting. No new permission.
- **New items pill**: when a quiet background refresh finds new titles while you are scrolled down Home, an "N NEW" pill appears at the top; tap it to jump up.
- **Settings tabs** fade at the right edge when more tabs are off screen.
- Housekeeping: removed an unused component. The vendored Slint now has a pull-to-refresh overscroll hook (see vendor/i-slint-core/FOYER_PATCH.md).
- **Search**: a clear (×) button in the search box, and your recent searches turn into suggestions that narrow as you type (all platforms).
- **Refresh from the keyboard** (Windows, Linux, and keyboards on Android): F5 or Ctrl+R refreshes Home, the library, Alerts or Requests with the same REFRESHING animation as a pull. Listed under Shortcuts.
- **Camera notch** (Android phones and tablets): the app now draws around a display cutout instead of leaving a black strip, and keeps its content clear of it. Test with Developer options > Display cutout. Windows and Linux are unchanged.
- Not in this build: swipe-to-hide on Continue Watching (it conflicts with the row's horizontal scrolling; long-press a poster for its menu instead).

## Foyer 0.36.0-beta.11

Beta, all platforms (anything platform-specific is marked).

- **Home carousel**: the large card at the top of Home is now a carousel of up to five slides: Continue Watching, Next Up, then newly added titles, in the order of your rows. Swipe, use the dots, the arrows (Windows, Linux, TV) or Left/Right keys. It moves on by itself every 8 s unless the system asks for reduced motion, and pauses while you touch it, point at it or focus it.
- **Square corners**: every remaining rounded shape is now square (2 px at most): switches, round buttons, the player's play and skip buttons, colour swatches, sliders and the minimised player.
- **Accessibility** (a standing requirement from now on, see AGENTS.md): outlines of buttons, fields and drop-downs now meet 3:1 contrast; faint text is lifted to at least 4.5:1; icon-only buttons have screen-reader labels (TalkBack on Android); touch targets are at least 44 px; Foyer follows the system's reduce-motion setting (Android "Remove animations", Windows "Show animations" off, GNOME animations off) and turns off its own slide and fade animations and the carousel's auto-advance.
- **Downloads**: smart downloads keep the next 1, 3 or 5 unwatched episodes of series you already keep offline (at start and after you watch something); optional deletion of watched downloads; an offline storage limit (5 to 100 GB); pause and resume the queue; retry for failed downloads; the space used is shown on the Downloads page. Where you stopped watching an offline copy was already sent to the server when it is back, which is how resuming across devices works.
- **Casting**: DLNA / UPnP TVs and speakers now appear in the cast picker beside Chromecasts and apps signed in to your server (all platforms; on Android it uses the same Wi-Fi multicast lock as Chromecast). Many DLNA TVs cannot play streams that need transcoding, so choose Original quality for them.
- Skip intro is unchanged: it uses the intro markers your server has (a Skip intro button, or automatic if switched on).

## Foyer 0.36.0-beta.10

**Pre-release of the redesign, all platforms.** It is published as a GitHub pre-release, so installed copies of Foyer do not offer it as an update, and a beta never offers the stable release either.

- **Windows and Linux**: the sidebar is now a flat docked panel with the FOYER wordmark, and Home gets the same hero as on phones (it follows your row order). Everything else in the redesign (page titles, section headings, flat cards, settings and accent picker, title pages, player) applies here too.
- **Android**: installs next to the current Foyer as "Foyer Beta". Phones get the bottom bar, a full-page More menu, three-across grids, and more forgiving touch scrolling.
- Packaging: the pre-release version is written as `0.36.0~beta.10` in the .deb, as release `0.beta.10` in the .rpm, and as `0.35.910` in the .msi, so each sorts below the final 0.36.0. On Windows and Linux a beta replaces the installed Foyer (same app); reinstall the stable build to go back.

## Foyer 0.36.0-beta.9

Beta (every platform; these are shared components).

- **Section headings** everywhere (home rows, Trending, Now playing, Cast, Episodes, Seerr and Server pages) are now small spaced capitals in the accent colour.
- **Posters and cards**: squarer corners, lighter titles, smaller quieter subtitles, thinner progress line and badges.
- **Title pages**: cast and crew show as compact cards instead of full-size posters; episodes are a hairline-separated list.

## Foyer 0.36.0-beta.8

Beta (touch scrolling applies on every platform).

- **Touch scrolling**: swipes were erratic (some flicked far too far, others did not glide at all) because Android delivers batched touch events almost at the same instant, which made the speed calculation swing wildly. Speed is now measured over at least 24 ms and capped, and identical-timestamp events no longer cancel the glide.
- **Styling**: remaining blue-tinted backdrops on title pages and the player menus are now warm like the rest, and the last pill-shaped chips (sign-in server list, Plex servers, request quota) are squared.

## Foyer 0.36.0-beta.7

Beta (Android; phone-only parts are marked).

- **More menu (phones)**: opens as a full page above the bottom bar instead of a floating panel: "FOYER" wordmark, larger rows, accent "LIBRARIES" label. Tablets, Windows and Linux keep the sidebar.
- **Player (touch)**: the bottom row no longer repeats the pause and skip buttons that sit in the middle of the screen. The subtitles button uses a subtitles icon instead of "CC" on every platform, and the compact tool buttons lose their boxes so the row is even. TV and desktop keep the full transport row.

## Foyer 0.36.0-beta.6

Beta (Android; both changes apply on every platform).

- **Touch scrolling**: fast swipes no longer get missed. A quick flick that produced only one touch sample now still glides, a swipe that starts a bit diagonal scrolls the page instead of being dropped, and the glide still starts if the last touch sample is slightly old. Sideways swipes on rows still go to the row.
- **Remaining pages**: Downloads, Alerts, Manage alerts, Requests, Recordings, Live TV, Server and the Requests sub-pages now use the same spaced-capitals page title as Home, Library and Settings.

## Foyer 0.36.0-beta.5

Beta (Android; the layout changes apply on every platform).

- **Title page banner (phones)**: the episode picture now runs to the top of the screen with Back floating over it, instead of sitting under a separate header strip, and it fades into the page with no hard edge.
- **Settings**: on phones, switches sit beside their text rather than under it. The accent picker has ten curated colours as large round swatches, then the custom picker under a "Custom" label. On Linux the default accent is now called "Foyer brass".
- Windows and Linux: same settings and accent picker styling; the floating Back button only applies to phone-width windows.

## Foyer 0.36.0-beta.4

Beta (Android; the layout changes apply on every platform).

- **Library, Favourites and Search grids**: on a phone held upright, posters now sit three across, sized to fit. Other sizes keep fitting as many as the width allows. Library and Favourites get the spaced-caps title and underline tabs.
- **Title page banner**: the episode still now fades into the page instead of ending in a hard edge above the title.
- Windows and Linux: same grid and banner styling; the three-across rule only applies to touch screens in portrait.

## Foyer 0.36.0-beta.3

**Beta (Android first; the theme is shared code)**
- Home: the large card at the top follows your own row order: it is the first of Continue Watching or Next Up, never a library tile. Its artwork fills in when the picture loads.
- Title page: a slim edge-to-edge banner for episodes (and a small poster otherwise) in place of the very large picture; the series logo sits on the left; lighter title; flat genre chips.
- Sign-in: a flat matte card with a spaced wordmark and an accent line, in place of the blue glass card and icon; flat buttons.
- Text fields, drop-downs and secondary buttons use a neutral panel colour instead of an accent tint.

## Foyer 0.36.0-beta.2

**Fixed (Windows, Linux and Android)**
- Next Up: a series you had finished could be missing when a new episode arrived, because only the server's first 16 shows (ordered by last watched) were asked for. Foyer now asks for up to 60 and shows the first 30. The home load also logs how many shows the server returned, to help check this against Emby.

**Beta (Android first)**
- Player: on touch, −10 and +30 buttons sit beside a brass play button over a flat scrim; the boxed control panel is gone.
- Settings: spaced-caps title, underline tabs and accent section labels. Calmer, more neutral field colours.

## Foyer 0.36.0-beta.1

**Beta: "Maison" redesign (Android first; the theme is shared code, so Windows and Linux builds of this branch look the same)**
- A new, quieter look: warm near-black surfaces, a brass accent, Inter type, hairline borders and matte bars in place of glass.
- The accent colour you pick tints the surfaces, borders and text throughout, not just the highlights.
- Installs beside the released Foyer (package `app.foyer.player.beta`, named "Foyer Beta"), with its own settings and sign-in. It never offers the released Foyer as an update.
- Every existing feature is unchanged.

## Foyer 0.35.8

**Fixed (Windows, Linux and Android)**
- Favourites and library pages: after searching, filtering by genre or letter, or changing the sort, opening an item and pressing Back now returns to what you had (the search, letter, genre, sort and Favourites tab), instead of the page's unfiltered start. Opening the page afresh still starts clean.

## Foyer 0.35.7

**New (Windows, Linux and Android)**
- The "Play next" prompt shows the title of the episode it will open.

**New (Windows and Linux; Android with a keyboard)**
- Keyboard: **N** plays the next episode and **P** the previous one. Settings has a new *Shortcuts* tab listing every player key. It is hidden on phones, tablets and TV, where it would do nothing.

**Faster (Windows, Linux and Android)**
- Moving from one episode to the next starts sooner: the series' episode list is kept for ten minutes instead of being fetched for every episode, and the next episode's details are fetched while the current one plays.

## Foyer 0.35.6

**Fixed (Windows, Linux and Android)**
- Pressing Next (or Previous) twice to skip an episode, especially at the end of one, could drop the app to the home screen. Presses now chain through the series, one after another.
- Pressing Next or Previous shows the title of the episode being opened straight away, and "Loading…" while it starts, as when you play from a page.
- Requests: after searching on Discover and opening a result, Back returns to the search results instead of the empty Discover page.

## Foyer 0.35.5

**Fixed (Windows, Linux and Android)**
- A file the server has not analysed yet (no media info in Emby) still would not start when transcoding: Foyer built the transcode address itself and the server never began. Foyer now asks the server for the address it would give its own apps and uses that.

## Foyer 0.35.4
**Fixed (Windows, Linux and Android)**
- A black picture with working sound, or a transcode that never starts, on a file the server has not analysed yet (Emby shows no media info for it). Foyer now asks the server to analyse such a file before playing it, as the server's own apps do, and if the picture still can't be read it plays through the server's transcoder.

## Foyer 0.35.3

**Fixed (Android)**
- Playback failing with "Couldn't play this (mpv error -13)". The video engine on Android had no list of trusted certificates, so any server reached over HTTPS failed, including a server entered as `http://` that redirects to `https://`. Foyer now gives the engine the phone's own certificate list. Windows and Linux already used the system's and are unchanged.

## Foyer 0.35.2

**New (Windows, Linux and Android)**
- Requests: studios, networks and genres are links. On a title's page the *Details* box has chips for its genres and its studios (films) or networks (series); tap one to see that studio's, network's or genre's titles, with a filter box and an All / Not requested / Requested / In library filter. *Load more* fetches further pages; the filter covers what is loaded.
- Requests: the Discover page now has Seerr's home rows: Movie genres, Studios, Series genres and Networks, between the trending and upcoming rows. Studios and networks show their logo, genres a backdrop. They work with touch, a mouse and a TV remote.

## Foyer 0.35.1

**New (Windows, Linux and Android)**
- Requests: a title someone has already asked for shows a greyed-out *Requested by Sam* button (or *Requested by you*) instead of nothing, so it can't be asked for twice; a film's 4K copy shows the same. Seasons in the request list say who asked for them, and a card's menu shows a greyed-out *Already requested*.
- Requests: a title's page has a *Details* box like Seerr's: status, cinema / digital / physical release dates (for the Seerr server's region, else the US), budget, revenue, original language, country and studios; for a series its first and last air dates, next episode, episode count and length, network and creators.
- Settings > Accounts > Password: change your Emby or Jellyfin password from Foyer. The current password can be left empty where the server allows it (an administrator, or an account without one); otherwise the server asks for it. Plex passwords belong to the plex.tv account, so on Plex the button opens plex.tv's account page in the browser instead.

## Foyer 0.35.0

**New (Windows, Linux and Android)**
- Home updates by itself when something is added to your server or watched on another device (it listens to the server instead of waiting for the next refresh). Not while a video plays.
- More of the server's remote control works: switching the audio or subtitle track, Go Home, opening an item's page, and play queues ("Play next" / "Play last", and every item of a multi-item Play, not just the first). Emby and Jellyfin; Plex has no such remote.
- "Downloads at the same time" (1 to 4, in Settings > Playback). A season or series now downloads several episodes together instead of one by one.
- Genre pages load in pages of 120 with *Load more*, instead of the whole library at once.

**Faster**
- Home asks for all its rows at the same time, so it fills in as fast as the slowest row rather than the sum of them.
- Playback starts sooner: the saved position, the episode list and the speed test now run together.
- Server responses are compressed (gzip), much less data for big libraries on mobile.
- Pictures already seen this session show at once when you go back to a page (kept in memory: 160 MB on Windows and Linux, 48 MB on Android).
- A quiet Home refresh no longer downloads and decodes every picture again. Downloads write to disk in larger pieces.

**Linux only**
- Sign-in tokens are kept in the desktop's keyring (GNOME Keyring, KWallet, through the Secret Service) instead of as plain text in config.json; the desktop may ask you to unlock it. With no keyring they are stored as before. If the keyring is later unavailable, Foyer asks you to sign in again.
- The .rpm depends on libraries rather than Fedora's package names, so a renamed Fedora package no longer breaks the install.
- *Install update* waits for another package install that is running (automatic updates) instead of failing on the lock.

**Windows / Android**
- Windows: tokens were already protected; no Linux keyring change. Android: unchanged storage, no new permission.

**Fixed**
- Switching to another saved server while Home was loading could leave the app unable to continue (a crash that broke its shared state).
- A download whose connection silently stopped could wait for up to 12 hours; it now gives up after a minute without data and resumes.
- With "Display missing episodes" on, autoplay could jump to an episode that isn't on disk, and downloading a series failed on each missing one.
- Downloading an item again for offline play no longer erases where you had stopped in the earlier copy.
- After *Load more* in a library with hidden items, pictures could land on the wrong posters.
- The remote-control connection notices a dead connection (after sleep or a network change) within about a minute and reconnects.
- One picture that kept failing no longer holds up the others while it waits to retry.

## Foyer 0.34.1

**Linux: Foyer installs its own updates**

- **Linux:** *Install update* (and *Install updates automatically*) now downloads the new `.deb` or `.rpm`, checks its signed checksum and installs it with your package manager. Your desktop asks for your password, then Foyer restarts into the new version. A copy not installed from the package, or on a system without `pkexec` and `apt` or `dnf`, still opens the download in the browser. Updating *to* this version from 0.34.0 or earlier is still done by hand.
- **Windows:** unchanged, it already updates itself.
- **Android:** unchanged, updates open in the browser (Google Play Protect).

## Foyer 0.34.0

**New (Windows, Linux and Android)**
- Seek-bar thumbnails. Hover with a mouse, or drag with a finger. Foyer uses the server's thumbnails when it already has them (Jellyfin trickplay; Emby only once it has taken chapter images) and otherwise makes them on your device, in memory only. A TV remote skips directly, so it shows none.
- Playback speed, in the player's audio menu.
- "Play next" timing, for videos with no credits marker.
- Subtitle size, colour and background box. Picture subtitles keep their own colour and box.
- Interrupted downloads resume at the next start. Watching with no server is sent to the server when it is back.
- Add to playlist from a poster's menu (Emby and Jellyfin).
- An optional PIN per profile when switching between saved servers and users. It is a courtesy lock, not security.
- Request a film in 4K, where Seerr is set up for it. Request cards on Home show a download progress bar.

**Android only**
- "Download on Wi-Fi only". Checked before each file starts, not during one. **New permission:** `ACCESS_NETWORK_STATE`.

**Fixed**
- The download list and notification log can no longer be left half-written.
- A damaged cached picture is fetched again instead of staying broken, and often-seen pictures are no longer pruned first. Changed series posters show up.
- Old issue replies are no longer announced again.
- A home row can't appear twice.
- The alerts check looks titles up several at a time, and the player asks mpv for less.

## Foyer 0.33.0

**New: picture fit, zoom and aspect ratio in the player (Windows, Linux and Android)**

- Thanks to G for reporting it: a video whose shape doesn't match the screen (a 2.39:1 film or a 4:3 show on an ultrawide or 16:9 screen) was boxed in with black bars on the sides and top, with no way to change it.
- The player has a new **Picture** button beside subtitles. It offers *Original shape*, *Fill the screen* (crops the edges instead of showing bars), *Stretch to the screen*, and forced 16:9, 4:3, 2.39:1 and 1.85:1 shapes, plus a zoom row (− / +, 5% a step; tap the value to put everything back).
- The choice is remembered for the whole series (or the movie), so the next episode opens the same way. Picking *Original shape* at 100% forgets it. The button turns the accent colour while a series has its own setting.
- Android and touch: works with taps and with a TV remote's D-pad like the other player menus.

**New: choosing between versions (Windows, Linux and Android; Emby, Jellyfin and Plex)**

- A title with more than one file (3D and 2D, black & white and colour, extended cut…) used to play the server's first file with no way to see the others. The server's default still plays unless you pick another.
- Before playing: a **Version** dropdown on the movie or episode page (shown only when there is more than one). Audio, subtitles and the file details switch to that version.
- While playing: the versions are listed at the bottom of the quality menu; picking one carries on from the same spot.
- The pick carries over the series: binge a show in black & white and every following episode that has a black & white file plays it. Picking the default again goes back to normal. The page's details line says how many versions there are.
- Casting plays the picked version. Downloads still save the server's default file.

**Fixed: player controls cut off on a phone held upright (Android)**

- In portrait the bar was too wide for the screen, so the subtitles button and everything after it were off the edge. On narrow screens the menus and buttons now sit on a second row.

## Foyer 0.32.1

**Fixed: Back and page memory (Android, Windows and Linux)**

- Back (the phone's button, the swipe, or Foyer's own arrow) now returns to the page you were on, not Home. Favourites was left out of the page history, so opening a title from it and going back dropped you on Home; it is in the history now. A page that fails to load also steps back one page instead of jumping to Home.
- Going back puts you straight at the spot you left on the page, with no slow glide.
- A series page remembers the season you picked: open season 30, play or open an episode, go back, and you are still on season 30 instead of season 1.

**New: A-Z filter on more pages**

- The All / # / A-Z row (already on libraries) is now on **Favourites**, **Requests** and the Seerr **Watchlist**. On Requests it filters the requests loaded so far; use *Load more* for the rest.

**Fixed: old "is ready" alerts coming back (all platforms)**

- A title you requested and already watched could be announced again days later, several at once. Foyer's record of what it has announced could be left half-written (Android stops background checks without warning) and was then read as empty, so every request from the last 14 days looked new. The record is now saved safely, and if it is ever missing or unreadable Foyer records what is in the library without announcing anything. A movie you have already watched is never announced.

**Fixed: stuck in landscape (Android)**

- Foyer no longer forces the screen into landscape for video, which left some foldables unable to return to portrait. Rotation now follows your phone's auto-rotate setting. The navigation bar still hides during playback.

## Foyer 0.32.0

**Fixed: the player controls vanishing mid-skip**

- Windows and Linux: while the pointer rests on the controls they stay up, however long, and hide only once it moves off them. Before, tapping skip a few times with a still mouse let the bar fade under the pointer, and the next click landed on the picture and paused it.
- Android: there is no hover, so every button press, seek or volume change restarts the 3-second timer instead.

**New: volume levelling (Windows, Android and Linux)**

- Evens out loud and quiet parts so you change the volume less, such as quiet dialogue next to loud music and effects.
- **Level** follows the programme, lifting quiet speech and easing loud moments. **Compress** squashes the range harder and adds a limiter so nothing clips.
- Off by default. Switch it in **Settings > Playback > Volume levelling** or from the **Audio** menu while a video plays. Whatever you pick stays that way for every video until you change it.
- Every platform gets it; nothing is left out. It applies to playback in Foyer, not to casting.

## Foyer 0.31.0

**New: Foyer for Linux** (new, with limited testing)

- **`Foyer.deb`** for Ubuntu 22.04 or newer, Debian 12 or newer and systems based on them, and **`Foyer.rpm`** for Fedora. 64-bit ARM (such as a Raspberry Pi 4 or 5): **`Foyer-arm64.deb`** and **`Foyer-arm64.rpm`**.
- Playback uses your system's mpv library, which installs with the package.
- Updates: Foyer tells you about a new version, and *Download update* opens the new package in your browser for you to install.
- Not on Linux: the tray icon, start at sign-in, window backdrops, refresh-rate matching, game controllers and HDMI-CEC. Their settings are hidden.

**Windows and Android**

- Fixed: a video that opens instantly, such as a download, could fail to play.

## Foyer 0.30.1

**New: a Manage alerts page (Windows and Android)**

- The **Manage alerts** button on the Alerts page now opens its own page instead of Settings.
- Every followed and requested title is listed with its own setting: every episode, once when it starts, when a season is complete, or never. Search to follow or mute any series or movie without opening it.
- **Select several** to change many at once, **Mute all requests**, and clear the alert history.
- **Include others' requests** (if your account may see them) and **Anything new on the server**, both off by default.

**Changed**

- **Requested series now alert you *Never* until you choose otherwise.** Set the default at the top of Manage alerts, or set titles one by one. Requested movies alert as before.
- "Once" means once per request, when its first episodes arrive, instead of every new batch.
- Only your own requests are announced unless you include others.
- Requests your server has already marked completed are checked too, so the last arrivals are not missed.
- Home updates by itself when an alert says something new is in the library, keeping your place.
- The followed list and the request and issue switches moved from Settings > Alerts to Manage alerts.

## Foyer 0.30.0

**New: a Windows installer**

- **`Foyer.msi`** installs Foyer for your account (no administrator prompt) with a Start menu shortcut. A first install shows one page: desktop shortcut, and start at sign-in. If you already use `Foyer.exe`, that page is skipped: your settings and choices are kept, and nothing new is switched on. `Foyer.exe` is still published, and both keep updating themselves.

**New: alerts while Foyer is closed**

- **Android** checks for new episodes, requests and issues in the background, every 15 to 60 minutes (later when the device is saving power). Switch it off under Settings > Alerts. After restarting the device, open Foyer once.
- **Windows** can start with you, in the notification area: Settings > Alerts > *Start Foyer when I sign in*.

**New: Live TV recording** (Emby and Jellyfin, if your account may manage recordings)

- Choose a programme in the guide to watch the channel, record it or its series, or stop and cancel. Scheduled programmes carry a red dot.
- A new **Recordings** page lists what is recording, scheduled, set to record as a series, and recorded, with Play, Stop, Cancel and Delete.

**New: sign in with Emby Connect**

- Pick **Emby Connect** on the sign-in page, sign in with your Connect email or user name, and choose one of your servers.

**New: game controllers, TV remotes and refresh rate**

- **Controllers** work on Windows (Xbox-style) and Android: D-pad or left stick to move, **A** select, **B** back. During playback: **Start** pause, **LB** / **RB** skip back / forward, **X** subtitles, **Y** audio (the last four on Windows; on Android, left / right skip).
- **HDMI-CEC on Windows**, through a Pulse-Eight USB-CEC adapter and its software (Settings > Advanced). Android TV already passes its remote to Foyer.
- **Match the screen's refresh rate** (Settings > Playback, off by default): on Windows while a video plays full screen, on Android where the screen offers a suitable rate.

**New: x86 Android**

- **`Foyer-x86.apk`** for Chromebooks and emulators (x86_64). Phones, tablets and TVs keep using `Foyer.apk`.
- Mouse-wheel and trackpad scrolling no longer crashes the app on Android.

**Android**

- The flat strip under the floating bottom bar is gone: pages show behind and below the bar, and still scroll clear of it.

**New on Android: a background service** (it only runs Foyer's alert check). No new permissions.

## Foyer 0.29.16

**Security (Windows and Android)**

- **The Windows video engine is now one fixed, checked build.** First launch used to take whatever was newest in a third party's releases and load it unchecked. It now downloads one named build (mpv `bcde6b93cc`, 12 November 2026) and refuses it unless its SHA-256 matches the one built into Foyer. Copies that already have an engine keep it.
- Your Emby / Jellyfin access key is only added to addresses on your own server. Subtitle and live TV addresses that point somewhere else (an IPTV provider, say) no longer get it.
- Plex access tokens are blanked from the player log, exported log files are blanked too (even while something is playing), and network error messages no longer include the address (which carried the token).
- **Windows:** the saved sign-in tokens and Seerr cookie are encrypted for your Windows account. If you go back to an older Foyer, you sign in again.
- **Android:** Foyer's data, including the sign-in token, is left out of cloud backups.
- The player no longer loads mpv scripts or calls yt-dlp. An `mpv.conf` can switch them back on.
- File names built from what the server sends can't leave the downloads folder.

**Fixes**

- **Android 8 and 9:** *Download as file* and *Export logs* work. They save to Foyer's own folder (`Android/data/app.foyer.player/files/Download/Foyer`), because the shared Downloads folder needs a permission there.
- **Android:** a video saved as a file is labelled as a video, not as text.
- **Windows:** saving a download never replaces an existing file; it is saved as `name (2)`.
- Removing an offline copy no longer deletes the half-finished *Download as file* of the same title, and removing a failed file download clears its partial file.
- The subtitle search window fits the screen on phones.
- The picture cache is trimmed to 500 MB when Foyer starts.
- No new permissions, no new libraries.

## Foyer 0.29.15

**Windows: updates restart properly**

- **Fixed: "Restart now" closing Foyer and never reopening it (Windows).** After an update Foyer starts the new copy and then closes itself, and the new copy waits for the old one to let go of the "only one Foyer" port. The old copy could take far longer than the 15 seconds the new one was willing to wait (it was still tidying up background network work), so the new copy gave up and quit, and opening Foyer from the Start menu did nothing until the old one finally ended. Foyer now always ends within about three seconds of its window closing, and the new copy waits up to 30 seconds. Closing Foyer in the normal way is quicker for the same reason.
- **Automatic updates now restart by themselves (Windows).** With *Install updates automatically* on, once an update is installed Foyer restarts into it as soon as nothing is playing or downloading (it checks every 20 seconds). If Foyer was hidden in the tray, the new copy stays hidden in the tray; if its window was open, it comes back open. A copy that has just restarted does not install another update on that start, so a failed swap cannot loop. Updating with the button still shows *Restart now* instead.
- A few lines in the debug log (`shutdown:` and `update:`) show how a close or restart went, if it ever misbehaves again.
- Android is unchanged (its updates still open the download in your browser).

## Foyer 0.29.14

**Android: updates download in your browser**

- **Android updates now open the download in your browser.** Settings > About still checks for a new version (and, if switched on, looks when Foyer opens and sends an "update available" notification). When one is found the button reads *Download update*: it opens the APK's link in your browser, and when the download finishes you open the file and tap Install. Android's own installer does the rest and refuses anything not signed with Foyer's key. This replaces the 0.29.9 to 0.29.13 download inside the app (Android's DownloadManager), which was hard to follow.
- **Why not install inside the app.** An app that declares the install permission or installs packages is blocked as harmful by Google Play Protect (a build with only that permission removed scanned clean; the same build with it did not). Foyer has neither, and now no longer downloads the file itself either.
- Windows is unchanged: it still downloads, checks the signed checksum and replaces `Foyer.exe` for you.
- No new permissions, no new libraries.

## Foyer 0.29.13

**Double-tap to skip, and the Android freeze is fixed**

- **Double-tap to skip (phones and tablets).** Double-tap the left half of the picture to jump back, or the right half to jump forward, by the steps set in Settings > Playback (the same ones as the skip buttons and the media keys). A round marker shows the jump on the side you tapped. A single tap still shows or hides the controls; it now waits a moment (about a quarter of a second) to tell the two apart. Windows and TV are unchanged.
- **Fixed: the app freezing on a black screen after a film ends or you leave the player (Android).** It could then show "Foyer isn't responding". When the player let the screen sleep again it called into Android's native-activity glue from the player thread, which can deadlock with the UI thread. The screen-on flag is now set by a small Java helper on Android's own UI thread. (This is the fix tested in 0.29.12.)
- **mpv's shutdown now has a 3-second limit**, so a stuck player can never keep the screen waiting, and closing the player writes a few lines to the debug log.
- **The mpv log is cleaned of access tokens at start-up**, so a hang or crash during playback cannot leave one in `mpv.log`.

## Foyer 0.29.12

**Android: fixes the freeze when a film ends or you leave the player**

- **Found and fixed the freeze.** After a film ended or you pressed back, the app could stay on a black screen and then show "Foyer isn't responding". When the player let the screen sleep again it called into Android's native-activity glue from the player thread, and that call can deadlock with the UI thread (a lock taken twice, once while waiting for a writer). The screen-on flag is now set by a small Java helper on Android's own UI thread instead, so the two can no longer wait on each other.
- Keeps the 0.29.11 safety net (mpv gets 3 seconds to shut down) and the extra debug-log lines for closing the player.

## Foyer 0.29.11

**Android: diagnostic build for a freeze when leaving the player**

- **Closing the player can no longer wait forever on mpv.** Some Android phones froze on a black screen after skipping near the end of a film and pressing back (then "Foyer isn't responding"). Foyer now gives mpv 3 seconds to shut down and, if it has not finished, lets go of it so the player closes. This is a safety net: the cause of the hang itself is still being tracked down.
- **More detail in the debug log** (Settings > Advanced): the steps of closing the player are now logged (`player:`, `play:` and `ui:` lines), so a freeze shows where it stopped.
- **The mpv log is cleaned of access tokens at start-up**, so a hang or crash during playback cannot leave one in `mpv.log`.
- Windows is unchanged apart from the same 3-second limit on mpv's shutdown.

## Foyer 0.29.10

**Android: updates without the install permission**

- **Google Play Protect no longer blocks Foyer.** It was flagging every build that carried the "install apps" permission as a harmful app, even builds it had accepted the day before. Foyer no longer asks for that permission and no longer installs packages itself.
- **Updating still happens in the app.** Settings > About > Install update downloads the update with Android's own download service (progress shows in a notification), checks it against the release's signed checksum, and then the "Foyer update" notification opens Android's standard install screen. Android still refuses anything not signed with Foyer's key. Downloaded updates are saved in Downloads/Foyer.

## Foyer 0.29.8

**Android: in-app updates are back**

- **Install update** installs inside Foyer again: it downloads the update, checks the signed checksum, and shows Android's standard install screen, with no browser. 0.29.7 had replaced this with a browser download while chasing a Play Protect block; the permission it needs (`REQUEST_INSTALL_PACKAGES`) is back, as in 0.29.0.

## Foyer 0.29.7

**Android: Google Play Protect (again)**

- Play Protect blocked Foyer as a "harmful app" again. Foyer no longer asks for Android's permission to install apps, and no longer installs its own updates: **Install update** now checks the signed checksum, then opens the download in your browser, and you open the downloaded file to install it. Android still refuses anything not signed with Foyer's key. The PackageInstaller helper is removed from the APK.
- Windows is unchanged (it still updates itself).

## Foyer 0.29.6

**Windows and Android**

- The subtitle menu no longer closes when you press the sync - / + buttons or Reset, so you can nudge the timing several times in a row. It still closes when you pick a track, open the subtitle search, or click outside it.
- Clicking an alert during playback no longer leaves the poster of what you were watching as the background of the page it opens (Alerts, Settings, a title).
- The subtitle slide and the controls' fade are smooth again (they were limited to the video's frame rate while the controls were up). Subtitles also move in finer steps where the player supports it.

## Foyer 0.29.5

**Windows and Android**

- Read alerts are readable again: they used a see-through fill that let a bright backdrop wash out the white text. They now use the same solid glass as unread ones, told apart by the accent border, the dot and a bolder title.

## Foyer 0.29.4

**Windows**

- Fixed the mouse pointer staying hidden in fullscreen with "Keep player on top" (the pin) enabled: the pointer is now put back explicitly when the controls return.
- Fixed a subtitle staying stranded in the middle of the screen when you go fullscreen while one is showing and the controls are up. It now moves to the right place straight away instead of waiting for the controls to fade and the next subtitle.
- New **Clock size** setting (Settings > Playback): Small, Medium, Large or Extra large. It applies only when the clock is always shown and the controls are hidden; beside the controls the clock keeps its size.
- Subtitles now slide smoothly when the controls hide or show, instead of stepping about four times a second.

## Foyer 0.29.3

**Manage alerts, and glass buttons everywhere (Windows and Android)**

- New **Manage alerts** button on the Alerts page opens a new **Alerts** tab in Settings. It lists every series you follow, each with a **Stop alerts** button, so a "New episodes of ..." alert can be stopped for good. The alert switches (including the system notification one) now live there too, and no longer depend on Requests being enabled.
- Every alert on the Alerts page now has an X to delete it.
- Settings buttons, tabs, setting groups, dropdowns and text boxes now use the same liquid glass as the bottom bar and sidebar: pill shapes, a lit rim and a soft shadow. Secondary pill buttons elsewhere use the raised glass too.

## Foyer 0.29.2

**Android TV and Chromecast with Google TV**

- The screen no longer falls asleep during playback: the keep-awake setting is re-applied every 15 seconds and kept on while moving to the next episode.
- Moving to the next episode no longer waits up to 8 seconds on a slow server before it starts.

## Foyer 0.29.1

**Download fixes**

- Cancel now works straight away, even while a slow server (an rclone or NAS mount) is still sending nothing.
- A download cut off by a dropped connection picks up where it stopped instead of starting over.
- Removing a failed or interrupted offline download now deletes its partial video too, so it no longer takes up space.
- Cancelling just as a download finished could make the next download of that item cancel itself; fixed.
- Saved file names that Windows rejects (trailing dots, names such as CON or NUL, empty titles) are now made safe.

**Casting**

- A malformed message from a Chromecast can no longer upset the connection.

## Foyer 0.29.0

**New look: liquid-glass navigation**

- **Phones and tablets:** the bottom bar is now a floating glass pill, with "More" as a separate round glass button beside it. The selected tab sits in a raised glass lens that stretches like liquid as it slides to the tab you pick.
- **Desktop and TV:** the sidebar is a rounded glass panel with the selected page as an accent-coloured capsule, in light and dark mode.

**Android: Google Play Protect**

- **No more "harmful app" block.** Play Protect was flagging Foyer when it was installed or updated. Two things changed: the media-controls helper (notification shade, lock screen and headset buttons) is now a normal `classes.dex` inside the APK instead of code loaded at runtime, and in-app updates are handed to Android through the standard PackageInstaller session instead of saving a file to Downloads and opening it. Updates are still checked against the signed checksum first, and Android refuses anything not signed with Foyer's key. The previous update file is cleaned up afterwards.

**Android TV / Google TV**

- **Opening a film, series or episode puts the remote on Play (or Resume)**, so Select starts it straight away.
- **The focused button is visible on the accent-coloured Play button** (it used to be ringed in the same colour as the button).
- **Up / Down in a grid goes to the item directly below** (and Left / Right to the one beside it) rather than to something nearby but off to the side. Up / Down no longer land on a control in the same row, such as a card's own corner button.

## Foyer 0.28.14

- **Android TV / Google TV and phones: the screen no longer sleeps during a video.** A Chromecast with Google TV went to its screensaver part-way through playback, and a phone could dim and lock. Foyer now keeps the screen on while a video is playing (as the Windows version already did); when you pause or the video ends, the screensaver and sleep work as normal.

## Foyer 0.28.13

**Android TV / Google TV**

- **Smoother video on TV sticks.** Video played at a few frames a second on a Chromecast with Google TV: every decoded frame was copied back to memory before being drawn, which that chip is very slow at. Android now uses zero-copy hardware decoding when the device supports it, and falls back to the old way when it doesn't. The player also reads ahead less (150 MB instead of 1 GB), as TV sticks have little memory.
- **Settings → Playback → "Decoding method" now shows on Android**: Automatic, Copy (compatible) or Zero-copy (fastest). If the picture glitches, try Copy.
- **Scrolling with the remote keeps headings in view.** Moving down to a row scrolled it flush to the top edge and cut off its heading; the page now leaves room above it, and a row keeps a bit of the next card showing at the side.

## Foyer 0.28.12

**Android TV / Google TV: the remote works**

- **The D-pad now moves to the nearest control in the direction you press**, like other TV apps: up and down between rows, left and right along a row (the row scrolls with you), and Select opens. It used to step through every control one at a time, and stopped working altogether after signing in because nothing kept the focus.
- **The menu opens with its labels while you're in it.** Foyer starts on it; press Right to go into the page, Left from the start of a row to come back. Back on a page goes to the menu, and Back on the menu leaves the app.
- **Player controls by remote.** Left / Right skip back and forward, Select pauses, and Up or Down brings up the controls with the focus on play / pause. From there the arrows move between all the buttons (previous / next episode, quality, audio, subtitles, cast), the menus they open work with the remote, and Back hides the controls. Desktop-only buttons (keep on top, full screen) are hidden on TV and phones.
- **Everything can be reached with the remote**, including the Requests pages (tabs, search results, requests, issues, users), episode lists, genres, the series link on an episode, notifications, search history, Favourites tabs, live TV channels, settings tabs, accent swatches, the cast picker and casting bar, skip intro / keep watching, subtitle search results and the audio sync buttons. Drop-down lists and the Options menu work with the arrows, and Back closes them.
- **Dialogs keep the remote inside them** (cast picker, request and report dialogs, confirmations, subtitle search), and Back closes them.
- Pressing Select on an empty sign-in field brings the keyboard up instead of trying to sign in with a blank password.

**Android**

- **Backing out of the home screen no longer breaks the app.** It now goes to the background like Home does. If Android does close it, the next launch starts fresh; before, it could not be opened again without a force stop.

## Foyer 0.28.11

- **Poster-hover backdrop no longer flashes.** When one backdrop replaced another, both layers faded at once and the page showed through for a moment, like a flash of white. The old backdrop now stays put underneath while the new one fades in over it.

## Foyer 0.28.10

**Casting grows real controls**

- **Tap the "Casting to …" bar** to open a controls sheet: a seek bar with the time, back / forward (your skip times), pause / play, stop, and, for episodes, **previous / next episode** on the same TV without restarting its player. The sheet also has **Audio**, **Subtitles** and **Quality** pickers. (The seek, track and quality controls work on Cast devices; other Foyer / Emby apps signed in to your server keep pause and stop.)
- **Subtitles now show on the TV.** They were never sent before. The one chosen on the title's page (else your remembered language, else the file's default) is burned into the picture by the server, so every subtitle type works on any Cast device. Changing audio, subtitles or quality restarts the picture for a moment at the same spot.
- **Quality starts at "Original (no transcoding)".** The file goes to the TV untouched, and the server transcodes only when it has to: when a subtitle is on (it is burned in) or when you pick an audio track other than the file's default. If the TV can't play the original, Foyer switches to a 1080p transcode by itself and says so. Pick a lower quality by hand for a slow connection.
- The casting bar no longer sits on top of the bottom navigation (it ignored the system gesture area on phones, which is most visible on a folding phone), and it clears by itself when the show ends or is stopped on the TV.
- Changing the audio track or subtitles no longer makes Foyer think the cast ended.
- Android: the phone now presents itself to the server as "Emby Theater" instead of "Android device", because the dashboard offered remote-control buttons for the Windows build but not for the phone.

**Downloads**

- **"Download as file" no longer reports a 0 KB file as finished.** A server that serves files from slow remote storage (rclone, a NAS) can answer straight away with an empty body while it is still fetching the file; Foyer took that as a finished download. It now checks the size against what the server says the file should be, waits and retries up to three times, and only then fails with a clear message. This covers offline copies too.
- **New setting: Settings → Advanced → Downloads → "Save downloaded files to"** chooses the folder "Download as file" saves to (empty keeps Downloads\Foyer). Windows and desktop only; Android keeps saving to its Downloads folder, and offline copies always stay inside Foyer.
- The Downloads page's progress bar was drawn from the middle instead of the left edge; it now fills from the left.
- The Downloads item in the sidebar shows how many downloads are still running (finished ones are not counted), like the Alerts badge.

## Foyer 0.28.8

- Casting to a Cast device now shows the title, a backdrop picture and "Casting from Foyer" on the TV. (A Foyer logo on the receiver itself would need Foyer registered as a Cast app with Google; this is the most the standard receiver allows.)
- Casting to a Cast device or TV now shows up on the server: Foyer reports the playback (start, progress every few seconds, pause, stop) to Emby/Jellyfin/Plex, so the session appears under Now Playing with the right user, and your position is remembered. The TV still streams straight from the server; the phone only controls it.

## Foyer 0.28.9

- Casting to a Cast device now plays the audio track chosen on the title's page (else English, else the file's default) instead of the file's default track.
- The server dashboard's Pause / Stop / seek buttons now control a Cast device while Foyer is casting to it (they did nothing before).
- On Android the server now lists the device as "Android device" instead of "Windows PC".

## Foyer 0.28.7

- Casting: Google Cast devices (Chromecasts, and TVs with Google Cast built in such as some Samsung models) were not being found on some phones even though Emby's own cast menu listed them. Foyer now searches with a proper mDNS client that joins the multicast group on every network adapter, which is how Chromecasts announce themselves. The previous search sent one question and listened for a direct reply, which many Chromecasts never send. What the search finds (or that it found none) is now written to the log, so a phone that still shows no Cast device can say why.

## Foyer 0.28.6

- **The poster-hover backdrop no longer flashes.** Moving the pointer quickly across posters used to flash a different full-screen backdrop for each one, dropping to the plain background in between. A backdrop now appears only once the pointer has rested on a poster for a moment, stays up briefly when you move to the next poster, and cross-fades into the next one instead of cutting. Only affects devices with a mouse; Android touch has no hover.

## Foyer 0.28.5

- **Casting shows everything you can cast to.** The list now shows apps signed in to your server together with standard Google Cast devices (including older Chromecasts that have no apps of their own), each as soon as it answers. Server apps are listed with the app and the user signed in on it (for example "Emby for Android · Mandy"), so an administrator can see who a cast would go to. The search for Cast devices now asks on every network adapter (a VPN or virtual adapter could send the question to the wrong network and hear nothing), and on Android it holds the Wi-Fi multicast lock, without which the phone discards the answers. I could not test this against a real Chromecast here, so please say if none turn up.
- Casting list: the panel is centred (it sat against the left edge), and the list scrolls when there are more devices than fit, with the Cancel button always on screen. The "Still watching?" and server-message dialogs had the same left-edge problem and are centred too. On phones the player's clock no longer sits underneath the cast button.
- Android: **video no longer looks like static**, and the interface is no longer garbled while a video plays. Text drawn after the video had started (the clock, the cast list) came out with black boxes around the letters, and the pause/play button turned into a white square. Found with a phone connected over `adb`: the video decoder's drawing leaves graphics settings behind that the interface drawing trips over, and the interface leaves settings that corrupt the next video frame. Foyer now resets to the defaults before the video is drawn and puts the interface's settings back afterwards. Windows is unchanged.
- Android: following the system font size (0.28.3) shrank the whole interface to about 80% on phones with a larger font setting, leaving black bands at the right and bottom. It now makes the text bigger and leaves the interface alone.

## Foyer 0.28.3

- Android TV: the D-pad can now leave a text field. Up and Down inside the sign-in boxes (and any other text box) move to the previous or next control instead of moving the text cursor, so you can get from the server address to the user name, password and Sign in button.
- Android: search now works with the on-screen keyboard. The keyboard keeps the word you are typing "in progress" until it is dismissed, so pressing Search or Enter searched the text without that last word, or nothing at all. Searching now hides the keyboard first, which finalises the word, and then searches what the box holds.
- Android: Foyer follows the system font size (Settings > Display > Font size). Because the interface can't scale text on its own, the whole interface scales with it.
- Android: the "Loading…" message in the player is centred on the visible screen.
- The timing log used while tuning picture-in-picture is now only written when debug logging is turned on in Settings > Advanced.

## Foyer 0.28.2

- Android: the APK now also contains a 32-bit ARM build (and the 32-bit video engine). Many Android TVs and set-top boxes run a 32-bit-only system even on a recent Android TV version, and refused to install Foyer with "This app isn't compatible with your TV". The one APK now installs on both 64-bit and 32-bit devices; it is larger because it carries both. If your TV still says it isn't compatible, tell me what `getprop ro.product.cpu.abilist` shows for it.

## Foyer 0.28.1

- Fixed the mouse pointer and player controls hiding while the cast device picker was open on Windows, which made it impossible to pick a device.
- Picture-in-picture (Windows): resizing is smooth now. Foyer follows the mouse and resizes and moves the window in one step instead of letting Windows resize it and correcting the shape afterwards. The window also remembers the size you made it for the rest of the session, so going out and back into picture-in-picture keeps it.
- Picture-in-picture and the in-app mini player: the buttons no longer fade away as the pointer moves onto them, so they are easy to click.
- Mini player: fixed the video freezing unless the mouse was moving over it. Found from a screen recording: the rounded, clipped mini player is cached as a layer, and the video frames are drawn into it without anything telling the cache they changed, so it only refreshed when hovering changed something. Every new video frame now marks it as changed. mpv also no longer waits inside its draw call for each frame's display time in the mini player, which was stalling the interface.
- Picture-in-picture resize: a recording showed the window growing before its picture had been redrawn (a grey band appeared where the new area was). Foyer now waits for the last resize to be drawn before applying the next one.
- Picture-in-picture resize is much smoother: timing showed mpv taking about 30 ms to redraw the video at every new window size, which capped resizing at about 20 steps a second. While you drag, the video now goes through a fixed-size picture that Windows just scales, and switches back to direct drawing when you let go.
- Mini player: going from full screen to the mini player no longer jumps. Building the pages behind it takes about 140 ms, and the shrink animation used to run through that freeze; it now starts once they are ready.
- Android: an attempt at the screen glitch where the player and the cast picker drew garbled icons and text. Video drawing now resets the graphics state it leaves behind. This was found from screenshots only and could not be reproduced here, so please say if it still happens (a wireless-debugging log would then pin it down).

## Foyer 0.28.0

- Fixed being signed out when a file on the server changes while you are watching it. If the title can no longer be found when you leave the player, Foyer now shows a short message at the bottom of the window and takes you to Home, still signed in. Only a genuinely expired sign-in goes back to the login page.
- Settings are split into tabs (Playback, Library, Appearance, Requests, Accounts, Advanced, About) and there is a search box at the top that finds settings by name or description, forgiving small slips.
- Opening the app no longer flashes the login page before Home when you are already signed in.
- The sidebar now highlights the library you are in (for example TV Shows) as well as the other sections.
- New setting, **Only show the time with the controls**: hides the clock while you watch and shows it only when the player controls are visible (paused or hovered).
- **Downloads** (Emby and Jellyfin, for users with "Allow media downloading" on the server). A title's Options menu and the press-and-hold / right-click menu on a poster now offer **Download for offline play** (kept inside Foyer, plays with no server) and **Download as file** (saved to Downloads/Foyer). On a season or series they download every episode. The new **Downloads** page in the sidebar shows progress and lets you cancel, play, remove or (on Windows) open the folder. You get a notification when a download finishes or fails (one for the whole batch for a season or series).
- **Offline mode.** If the server can't be reached and you have offline copies, Foyer stays signed in, shows an "You're offline" banner with **Try again**, greys out the sidebar sections that need the server, and shows your downloads, which play normally. Playback progress isn't sent to the server while offline. Titles with an offline copy play from disk even when you are online.
- **Casting.** A cast button on movie and episode pages and in the player's top bar opens a device list: **Chromecasts** on your network, and **other apps signed in to your server** (Emby / Jellyfin TVs, phones, browsers). Casting from the player continues from where you are and stops playback here. While casting, a bar at the bottom shows the device with pause/play and stop. Chromecasts get a 1080p H.264 stream from your server, so the server must be reachable from the Chromecast. This could not be tried against a real Chromecast here, so please report anything odd. On Android, some phones only answer Chromecast discovery when the Wi-Fi allows multicast; the server-app list always works.
- Windows mini player: smoother. The video is no longer redrawn when only the interface changes (dragging, hovering), and the graphics setup is done once instead of every frame. This could not be profiled with a real video here, so please say if it is still stuttery.

## Foyer 0.27.1

- Requesting a series: no season is ticked for you any more, and if your account has a series request limit the request window shows how many seasons you have left. You can no longer tick more seasons than that, which stops requests failing when you picked more than you were allowed.
- Android: the navigation bar, and the taskbar on Samsung foldables, hide while a video plays so they no longer sit over the controls. Swipe from the edge to bring them back for a moment.
- Debug logging: **Save copy to…** (Windows) lets you pick a folder to copy the log files to, and **Save to Downloads** (Android) copies them to the Downloads/Foyer folder on the phone, so you can find and send them without a computer.

## Foyer 0.27.0

- Rich notifications. New episodes, requests that are ready and updates now come with the poster, and clicking them takes you to the right place.
  - **Windows:** modern toasts with the poster beside the text and working buttons: **Play** and **Open in library** for a film or episode, **Open settings** for an update, **View issue** for an issue. Clicking the toast itself opens the title. Buttons work while Foyer is running (it stays in the tray); a toast clicked after Foyer has quit just opens nothing.
  - **Android:** the notification shows the poster, and tapping it opens Foyer on that title (or Settings for an update, or the issue). Android lets Foyer notice a tap while it is running in the background by watching the notification disappear as the app comes to the front, so a tap is picked up within about a second. No action buttons on Android yet.
  - **In the app:** the banner shows the poster with Play and Open buttons, and the Alerts page shows a poster beside each alert that has one. Episodes use their series' poster.
- Going back to a page now glides to where you were instead of jumping there.

## Foyer 0.26.12

Hotfix.

- Fixed Report a problem freezing the app (Windows) or showing "not responding" (Android) when opened from Options on a library series, season or episode page. The dialog was waiting on a lock it already held. Opening it from a Seerr title page was unaffected.

## Foyer 0.26.11

- Going back (Back button, gesture or the on-screen arrow) returns you to where you were on the page, instead of the top. This works on every page, including lists and detail pages that load their content a moment after opening. If you start scrolling first, Foyer leaves it alone.
- Requests: the Request button no longer shows on a title that is already requested, in progress or available. A series still shows it while it has a season nobody has requested.

## Foyer 0.26.10

- Report a problem (both platforms): clearly labelled drop-downs. Problem is multiple choice (Video, Audio, Subtitles, Other), Season is a drop-down of the show's real seasons, and Episodes is a multiple-choice list with Select all / Clear, so several bad episodes need one report, not one each. Seerr issues hold a single problem type and episode, so Foyer files one issue per ticked problem and episode and tells you how many it sent. The dialog is also centred on narrow screens.
- Detail pages: Notify me of new episodes, Hide, Remove from Continue Watching and Report a problem now live in one "Options" menu instead of a stack of buttons, which saves a lot of room on phones and foldables.
- Slimmer detail pages: Resume / From beginning (or Play) come first with the Options button, watched, favourite and info icons beside them (on a second row when narrow), then Audio and Subtitles as two slim boxes side by side ("Audio: English", "Subs: English").
- New setting, off by default (Settings > Library): Description behind an info icon. Titles then show no description on the page; the ⓘ button opens it. Media info (codecs and streams) now has its own wrench button, so the two never share a panel.
- Foldables, landscape and wide windows: fixed the description, buttons and Play row overlapping the Seasons and Cast & crew rows. The header's text column had a fixed height, so it could not grow; it now sizes to its content.

## Foyer 0.26.9

- Detail pages (movie, episode, series, season): fixed the description and the buttons sliding under the Cast & crew row on foldables and other mid-width screens. The header now measures its wrapped text (title, details, description) at its real width instead of assuming one line.
- Long descriptions collapse to five lines with a Read more / Show less toggle, so the header stays a sensible height however much text the server has.
- Requests tabs: on phones and tablets the tab row is now a drop-down (Discover, Requests, Watchlist, Issues, Users), since a sideways-scrolling row hid the tabs that were off screen. Desktop keeps the tab row.

## Foyer 0.26.8

- Requests: the number of requests you have left (movies and series) now shows as two slim pills under the tabs on every Requests page, not just Discover. Each has a bar that drains as you use requests, and turns amber when low and red at zero.
- Android: phones and tablets use the bottom navigation bar in landscape too (including a foldable's inner screen), instead of the sidebar. It still sits above the system bar / taskbar.
- Android: the "Hide", "Remove from Continue Watching" and "Report a problem" buttons stack at their natural width instead of stretching across the whole page.

## Foyer 0.26.7

- Episode and movie pages get a Subtitles drop-down beside Audio. It always shows (Off at minimum), and the language you pick is remembered: it is chosen first on every other title that has it, ahead of English and the file's own default. Picking Off is remembered too. Picture-based subtitles (e.g. PGS) aren't listed here; use the player's subtitle menu for those.
- The Audio drop-down now shows even when a file has only one audio track.
- Detail pages on foldables and other mid-width screens: the header grows to fit its buttons, so the watched, favourite and Play buttons no longer slide under the next section.
- Posters that failed to load (a dropped connection) are retried automatically, and a season or episode with no picture of its own shows its series' poster instead of a blank box.

## Foyer 0.26.6

- Press and hold a poster (Android) or right-click it (Windows) for a menu: Play / Resume, Open details, Mark watched / unwatched, Add to / Remove from favourites, Follow for new episodes, Remove from Continue Watching, and Request on Seerr titles. It only offers what Foyer can do for that title.
- Series and seasons now have watched and favourite buttons on their detail page (only episodes and movies did before).
- Android: real picture-in-picture. The PiP button in the player shrinks Foyer into Android's floating video window, and on Android 12+ pressing Home or swiping up while a video plays does it automatically.
- Android: playback now registers as a media player, so the notification shade, lock screen and headset buttons show the title and control play, pause, previous, next and seek.
- "Notifications" is now "Alerts" everywhere (navigation, page heading, settings).
- Build: the Android build now uses a patched cargo-apk (adds the picture-in-picture manifest flag) and compiles a tiny Java helper for the media controls; see `.github/scripts`.

## Foyer 0.26.5

- Android: the Back button/gesture now goes to the previous page instead of closing the app (and closes the side menu first).
- Android: the bottom tab bar clears the system navigation bar and gesture area (foldable inner screens, three-button navigation).
- Android: the centre pause/play button is drawn as shapes, so it no longer changes appearance.
- Android: detail pages on foldable/medium-width screens stack the picture above the text so no buttons are cut off.
- Player: a live clock (12 or 24 hour) in the top right that slides into the corner when the controls fade; toggle in Settings. Works on both platforms.
- Windows: resizing the picture-in-picture window keeps the opposite corner fixed.
- Requests moved up to sit under Favourites in the navigation.
- Android: mini player/PiP buttons stay hidden (real Android PiP needs a packaging change).

## Foyer 0.26.4

### 🐞 Fixes

- **Windows notifications say "Foyer".** Toasts showed up as coming from "Windows PowerShell"; Foyer now registers its own name and icon with Windows at start-up so they are labelled correctly.
- **Notifications page on a phone.** The Mark all read / Clear all buttons sit under the title instead of being cut off, the title lines up with them, and each notification grows to fit its text instead of spilling out of its card. On a phone the hint says "tap to open" instead of "click to open".

## Foyer 0.26.3

### ✨ Highlights

- **Android: the keyboard no longer hides what you type.** When the on-screen keyboard opens, the sign-in card and the page above it move up so you can see the field (and the bottom bar steps out of the way). This covers the Foyer and Requests sign-ins.
- **Android: videos play in landscape.** A phone or tablet turns to landscape when playback starts and goes back to normal when it stops, so the whole control bar is always visible.
- **Android: a big play / pause button** in the middle of the video while the controls are showing. A tap on the video shows or hides the controls.
- **A proper Android app icon** that fills your launcher's shape (round, square or squircle) instead of sitting on a white circle.

### 🐞 Fixes

- **After watching, you land on the episode you finished on** (Windows and Android). If you started an episode from its page and autoplay carried on to later ones, backing out of the player now shows the last episode you watched, not the one you started on.
- **Windows: the picture-in-picture window can be resized again.** It has no frame, so there was nothing to grab; dragging any edge or corner now resizes it (it keeps the video's shape).
- Android: the in-app mini player and the shrink-the-window picture-in-picture are desktop features; their buttons no longer appear on Android, where they left the screen broken. Real system picture-in-picture for Android needs changes to how the app is packaged and is planned.

## Foyer 0.26.2

### ✨ Highlights

- **Android: a proper phone layout.** Held upright, the navigation moves to a bar along the bottom (Home, Search, Favourites, Alerts, More; *More* opens the full menu with your libraries). In landscape the side bar stays.
- **Settings fit small screens.** Each setting's control now sits under its text on a phone instead of running off the edge, and the descriptions no longer overlap. Options that only make sense on Windows (tray, F11, keep on top, window material, decoding method) are hidden on Android, and notifications are labelled as system notifications.
- **Title pages fit a phone.** On narrow screens (movie, episode and series pages, and request pages) the picture sits on top with the text and buttons underneath, and the buttons stack instead of running off the edge. The library's sort and filter menus and pop-up messages also shrink to fit.
- **Readable menus.** The navigation bar and menu are solid on Android instead of see-through, so text over busy artwork stays legible.
- **Material You colours on Android.** Settings → Appearance → Accent colour can follow your phone's wallpaper colour (Android 12 and newer), and does by default on a new install. The colour picker fits a phone screen.
- **App icon on Android.**

### 🐞 Fixes

- **Scrolling rows no longer fight the page.** Dragging a row of posters sideways used to scroll the whole page down if your finger drifted even slightly, which made rows hard to swipe on a phone and unreliable to drag with a mouse on Windows. A drag now goes to whichever way you are mostly moving, and rows follow your finger instead of lagging behind it. The Requests page no longer pans sideways as a whole.
- **Requests on a phone.** The Seerr sign-in box is centred, and the Requests header, tabs and search box fit the screen (the tabs scroll sideways on their own).
- Android player: the transport controls no longer flash black boxes as they fade in, they appear instantly, and tapping the video shows or hides them instead of pausing (use the play button to pause).

## Foyer 0.26.0

### ✨ Highlights

- **Foyer for Android and Android TV.** Every release now also publishes `Foyer.apk`: one app for phones, tablets, and Android TV / Google TV / Chromecast with Google TV. It has the same library, search, Seerr, notification centre and player as Windows, with hardware decoding through MediaCodec and a bundled LGPL libmpv.
- **Made for touch and for a remote.** On phones and tablets controls are bigger and easier to tap. On a TV the remote's arrows move around the screen with a visible focus ring, **Select** activates, and **Back** goes back. Every control in the Windows app can now be reached and used from the keyboard too (Tab, Enter or Space), with a focus outline.
- **Updates on Android.** *Settings → About* checks for a new version, verifies the signed checksum and opens Android's installer. Android notifications are used for new episodes, issues and replies.
- **One build, two apps.** The release builds Windows and Android together; if either fails, nothing is published.

### 🔧 Under the hood

- The code is split into a shared core (`foyer-core`: settings, playback quality rules, formatting) and a platform layer for everything that differs per system. Windows behaves as before.
- Fixed the project not building on non-Windows systems (a misplaced platform attribute).

## Foyer 0.25.1

### ✨ Highlights

- **Subtitle sync.** The subtitle menu now has a sync bar at the top: −1s, −0.1, +0.1 and +1s nudge the subtitles earlier or later, and clicking the value resets it. For downloaded subtitles that are a second or three out.

### 🐞 Fixes

- Mini player is the right way up, and the player is smoother while the controls fade (the large blurred shadow behind the control bar made every frame slow, which also made the subtitle slide look choppy).
- Picture in picture has no title bar and keeps the video's aspect ratio when resized; the shrink and PiP buttons sit at the far right of the header.

## Foyer 0.25.0

### ✨ Highlights

- **Mini player.** The new shrink button (top right of the player, next to the title) minimises the video into a small window in the corner of Foyer, so you can browse and change settings while it plays. Hover it for pause, close and expand; click it to grow it back to full size with a smooth animation. Starting something else from the mini player replaces what's playing.
- **Picture in picture.** The button beside it turns Foyer into a small, borderless, always-on-top video in the corner of your screen. Drag it anywhere; hover for pause, close and a button to go back to the full window (Esc does the same).

### 🐞 Fixes

- Subtitles now glide up smoothly when the controls appear, instead of stepping at a few frames a second.
- After a right-click hides the controls, they stay hidden for 1.5 seconds even if the mouse twitches, so you have time to move it out of the way.

## Foyer 0.24.1

### 🐞 Fixes

- Fixed the player freezing (stuck on "Loading…", no controls, audio only) when the server was slow to serve a subtitle. Subtitles now load in the background.
- Space and the arrow keys work again: the player takes keyboard focus when playback starts.
- Scroll the mouse wheel over the seek bar to scrub (about 5 seconds per notch).

## Foyer 0.24.0

### ✨ Highlights

- **Plex support.** Pick **Plex** on the sign-in page, sign in with your Plex account, and choose any server you have access to (yours or one shared with you). Foyer finds the best connection itself, on your network first. Libraries, Continue Watching, Next Up, search, genres, cast pages, resume, watched marks, favourites, intro / credits skipping, chapters and quality presets all work. On a Plex server you own, the **Server** page shows sessions, scheduled tasks, libraries and recent activity, with Scan libraries and Stop stream.
- **Jellyfin support.** Jellyfin servers sign in the same way as Emby.
- **The sign-in page works out what you pasted.** Paste an address and Foyer asks the server what it is (Emby, Jellyfin or Plex) and sets a type dropdown for you. If it guesses wrong, change it by hand.
- **Multiple servers.** Turn on **Multiple servers** in Settings, add more with **Add**, and a switcher appears above Home in the sidebar. Switching signs you in with the saved login, so there is no password to retype. Remove a server from the same Settings list.

### 🎬 Player

- Embedded text subtitles are now fetched from the server and shown instead of mpv's own copies, which could freeze playback on remote files. Subtitles the file marks as default or forced are selected automatically, and the subtitle key steps through the available tracks.
- Screenshot button, with a confirmation in the top-right (also kept in the notification centre).
- Transport controls reordered: previous, back, play, forward, next.
- Subtitles slide up above the controls while they are showing, and right-click hides the controls.
- A vertical volume pop-up on the mute button when the player window is narrow.

### 🔧 Other

- Seerr on a Plex server: use "Plex account (current sign-in)" instead of typing a user name and password (Overseerr only).
- A server you can't sign back in to now shows a message on the sign-in page instead of doing nothing.
- On Plex, the controls that can't work there are hidden: Restart / Shut down, and the remote-control buttons on other users' sessions (Plex only lets you stop a stream).
- Not on Plex: Live TV and Emby's dashboard remote control for this device.

## Foyer 0.23.2

- Fixed: remote Rewind / Fast-forward from the server dashboard could freeze or crash Foyer, and the next command (such as a message) with it.

## Foyer 0.23.1

- Fixed: other users' sessions on the Server page could no longer be remote controlled. Foyer now identifies to the server as "Emby Theater" again, as it did before 0.21.0.
- Posters: a smaller minimum size, plus an optional auto-size setting for small windows. With auto-size on, the size dropdown acts as a maximum.

## Foyer 0.23.0

- **Favourites** has its own sidebar button (your hearted items, with TV / Movies / Other tabs and search). Playlists now shows only the server's playlists.
- Seek bar: click and drag to scrub, and chapter markers show as ticks.
- Back button lines up with the top of the sidebar; library pages no longer leave a big gap under the title.
- Seerr: you're also notified of replies on issues you've commented on, not only ones you reported.
- Hide spoilers now also hides the summary on an unwatched episode's own page.

## Foyer 0.22.0

> **One combined changelog: everything since Foyer 0.12.0.** 0.12.0 shipped without release notes, so this covers every release from 0.12.0 up to and including 0.22.0. Later releases get their own notes.

### ✨ Highlights

- **Foyer is now a proper Windows media app.** Media keys, the Windows media flyout and remote apps all control playback, and the screen stays awake while a video plays.
- **Browse like you mean it.** Library filters stay put while you scroll, every library has its own search, genres are clickable, and TV shows finally have a Play button.
- **Pictures stop reloading.** Posters are cached on disk, so lists feel instant but the content is always fresh.
- **A real admin "Now playing" view.** See who is watching what, with transport controls, seeking and messages, like the Emby dashboard.

### 🎬 Playback

- Fade transitions and tidier, aligned transport controls with spaced-out time text.
- Previous / next episode buttons that cross seasons.
- Rewind and skip-forward seconds are configurable in Settings.
- "Still watching?" prompt after 5 autoplayed episodes in a row.
- With autoplay off, the player stays on the last frame with **Play next** / **Keep watching** buttons.
- Cursor hides along with the controls; leaving playback leaves full screen.
- **Your place is saved from 5 seconds in** (it used to take 10), and it is saved to the server so it follows you to other devices.
- Windows media controls: the system flyout, keyboard media keys and remote apps.
- The display no longer goes to sleep while you're watching.
- Foyer now identifies itself to your server as **Foyer** in the dashboard.

### 📺 TV shows & movies

- **Play / Resume button on series pages**: continues the episode in progress, otherwise the first unwatched.
- **Play button on season pages**, same logic.
- Seasons now sit **above** cast & crew.
- Seasons without a poster use the series poster.
- A series with a single season skips the season "folder" and lists its episodes directly.
- Season cards open their own season pages.
- **Episode descriptions**: rows read `S01E02 - Name` with the synopsis beneath.
- **Hide spoilers** setting blanks the description of episodes you haven't watched.
- **Clickable genres**: click Comedy or Animation to see everything in that genre.
- The episode logo and "Series S1E2" subtitle link back to the series page.
- Hide any title from every list (undo in Settings), and remove items from Continue Watching.
- Hidden titles are also dropped from *More like this*.

### 🔎 Libraries & search

- **Sticky title and filter bar** in Movies / TV Shows, so you can always sort and filter.
- **Search inside a library**, independent of the global search.
- Favourites search, with no more 300-item cap.
- Playlists and favourites get **Mine / Server** tabs, and favourites split into TV and Movies.

### 🏠 Home

- **Recently added** shows what reached your server lately, whatever its age.
- **Recently released** (new) sorts by release or air date.
- Hide and reorder every home row.

### 🖼 Look & feel

- **Image cache**: posters and artwork are kept on disk, so they don't reload every visit. Lists are always fetched fresh, so a new show's poster loads and nothing else does.
- **Skeleton placeholders** pulse where a poster will be, then the image fades in.
- **Back button** left the sidebar. It slides in at the top of any page with somewhere to go back to. Mouse back and keyboard Back work everywhere.
- Adjustable poster size and remembered window size and position.
- Fixed an unreadable media-info panel in glass mode.
- Optional banner art on hover.

### 🎟 Requests (Seerr)

- Native Seerr screens: discover, search, request, issues, and an admin view.
- **Report a problem** from any movie, series, season or episode page.
- Seerr cast pages everywhere: click any actor, with search and filter.
- "View all" rows, a full **watchlist**, and a watchlist button on titles.
- Hover a title for its blurb and a one-click Request button; your remaining request quota is shown.
- Seerr's real reason is shown when a request is refused (for example quota).
- **New setting**: automatically remove a title from your watchlist once you've watched it.
- Fixed watchlist removal.

### 🔔 Notifications

- A notification centre that logs everything Foyer announces.
- **Follow a series** with the bell to hear about new episodes.
- Tray icon, with an option to close to the tray.
- **Server update alerts**: admins are told when a newer Emby Server is available.

### 🛠 Admin

- **Now playing** replaces the sessions list: only people who are actually watching, with a thumbnail, what they're watching, a progress bar you can click to seek, previous / rewind / play-pause / fast-forward / next / stop, and the send-message box.

### 🧰 Under the hood

- Fixed a deadlock when opening a title in your library from Seerr.
- Assorted small fixes and polish across all of the above.
- Android and Android TV plan added to `docs/`.

### Where it started: Foyer 0.12.0

The first public build: a native Rust and Slint client for Emby with mpv playback, library browsing, a Live TV guide, remote control, Seerr requests, skip intro / play next, notifications and signed self-updates.
