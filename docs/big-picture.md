# Big Picture, and watching on a TV

Big Picture puts Pastel Media Pro over the whole screen, above every other window and the Windows taskbar,
and draws everything larger. It is made for a TV and a controller: the PC runs the app, and the TV shows it
through [Sunshine](https://app.lizardbyte.dev/Sunshine/) (on the PC) and
[Moonlight](https://moonlight-stream.org/) (on the TV).

## Entering and leaving

| How | What it does |
|---|---|
| The button at the top right, or **F11** | Big Picture on and off |
| A shortcut that ends in `--big-picture` | Opens the app in Big Picture. If the app already runs, that window goes into Big Picture |
| **Settings → General → Start in Big Picture** | Every start opens in Big Picture |
| The first press of a controller in the normal window | The app asks once whether to open Big Picture (**Settings → General** turns the question off) |
| **B** on a controller, **Esc**, or the **Back** button at the top left, on a page with nothing to go back to | A menu: **Leave Big Picture**, **Close Pastel Media Pro** |
| The last button of the bar at the top | Leaves Big Picture |

**Settings → General → Size in Big Picture** sets how large everything is drawn: 100 %, 125 % or 150 %.
150 % on a 1080p TV gives the page the room of a 1280 × 720 screen.

While Big Picture is on:

- the sections (Player, Music, Streaming, Library) are a bar across the top, with **Back** before them and
  Help and **Leave Big Picture** after them; tiles, text and buttons are larger, and what has the focus has a
  thick ring. The profile menu and Settings are in the normal window only;
- a playing video always fills the screen; the player's full screen button leaves Big Picture;
- the mini player is closed, and the window has no buttons of its own and is not moved;
- nothing opens another window, because it would lie under this one: Open files, Add a folder, Choose an
  image and "Open its page" are not done, and a note says so. Leave Big Picture (F11) for those;
- when the screen's resolution changes (Sunshine sets the TV's when a stream starts), the window is laid
  over the whole screen again within two seconds.

## With arrows and OK alone

A TV remote has arrows and OK, and often nothing else that reaches the app. In Big Picture that is enough:

| What | How |
|---|---|
| Another section | **Up** from the top of a page reaches the bar; **left** and **right** move along it, **OK** opens |
| Back | The first button of the bar. In a video: **up** on the picture, then **OK** on its Back button |
| A video's controls | **Down** on the picture goes to Play (first to "Skip intro" or the next episode, when one is offered); the arrows move between the controls. **Left** and **right** on the picture go back and forward 5 seconds, **OK** plays or pauses |
| A slider (the time, the volume) | **OK** goes into it, the arrows change it, **OK** comes out |
| Typing (a search, a name) | **OK** on the field brings up a keyboard on the screen. Its **Done** key puts it away. A dialog that opens on a name brings it up by itself |
| Leaving Big Picture, closing the app | The last button of the bar; or Back on a first page, which asks |

## The shortcut

```
"C:\Users\<you>\AppData\Local\Pastel Media Pro\pastel-media-pro.exe" --big-picture
```

A launch with `--big-picture` while the app already runs does not end at once: it tells the running app,
then stays (it shows no window) until that app closes. A program that starts the app for a TV takes the end
of what it started for the end of the app, so this keeps it from stopping too early.

## Sunshine (on the PC)

In Sunshine's web page, under **Applications**, add one:

| Field | Value |
|---|---|
| Application Name | Pastel Media Pro |
| Command | `"C:\Users\<you>\AppData\Local\Pastel Media Pro\pastel-media-pro.exe" --big-picture` |
| Working Directory | Leave empty: Sunshine then uses the folder the program is in |

Put it under **Command**, not under **Detached Commands**: Sunshine follows a command until it ends, and
forgets a detached one as soon as it has started.

Choosing **Close Pastel Media Pro** in Big Picture's menu ends the command. **Leave Big Picture** keeps the
app open in its normal window, on the PC's desktop.

## Moonlight (on the TV)

- **An Xbox controller** paired with the TV or plugged into it arrives on the PC as a controller, and works
  as listed in the app's Help ("Controller and remote").
- If the TV does not know the controller when it is plugged in with a cable, Moonlight's settings have,
  under **Gamepad Settings**, **Xbox 360/One USB gamepad driver**.
- In the same place, **Mouse emulation via gamepad** ("Long pressing the Start button will switch the
  gamepad into mouse mode") turns the controller into a mouse when Start (the Menu button) is held. If the
  controller suddenly moves a pointer and no longer the focus, hold Start again.
- **The TV's own remote:** its arrows and OK reach the app as a controller's D-pad and A where Moonlight
  passes them on. **Its Back button does not reach the app:** the TV takes it and leaves the stream. Use the
  **Back** button on the screen instead: the first one of the bar at the top, and in a playing video the one
  that **up** goes to ("With arrows and OK alone", above).

## When a controller does nothing

- **Settings → About → Test keys and controller** lists every key and controller button that reaches the
  window, as it is pressed. Nothing listed means it stops before the app (the TV, Moonlight, Sunshine or
  Steam), not in it.
- A controller only acts while the app's window is the one in front.
- **Steam, when it runs on the PC,** can turn a controller into a mouse and keyboard on the desktop (its
  "desktop layout"). If the controller moves the pointer although Moonlight's mouse emulation is off, close
  Steam, or switch its desktop layout off in Steam's controller settings.

This page was written from the app's own code and from Sunshine's and Moonlight's documentation. The steps
for Sunshine, Moonlight and Steam have not been tried on a TV by the people who wrote the app's code; if one
of them is wrong, please say so in an issue.
