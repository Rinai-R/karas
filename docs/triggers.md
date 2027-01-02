# Triggers

A trigger has a script wake a bot. Karas only knows which bot, and what it is to do; when that happens, and why, is up to the script. Karas brings no scripts and watches nothing itself. One can run from cron or launchd, a Git hook, CI on this Mac, or a loop in a terminal.

## Setting one up

Triggers are in `settings.jsonc`, in `~/.config/karas`, or `~/.config/karas-dev` for Karas Dev:

```jsonc
"triggers": [
  { "name": "Deploys", "bot": "ATRI", "prompt": "See whether something is wrong." }
]
```

- `name` is what the script calls it by. No two may have the same.
- `bot` is the name of a bot in Karas. If you rename the bot, change it here too.
- `prompt` is what the bot is to do with what comes.
- `icon` can be left out. It stands before the name in the conversation: `bell`, `clock`, `calendar`, `rocket`, `code`, `merge`, `bug`, `mail`, `chat`, `news`, `chart`, `server`, `package`, `shield`, `star` or `weather`, an emoji, or a picture such as `~/Pictures/trip.png`. A path without `/` or `~/` before it begins in the folder of the settings.
- `main` can be left out. With `true` the bot is told in its main session, the one that opens when you click the bot, instead of in a new one each time. That suits what comes once a day, such as a brief. See [In the main session](#in-the-main-session).
- `cwd` can be left out. It is the folder the sessions start in, and so the workspace they are in, such as `~/project/shop`. Without it they start where the bot's main session is, or in your home folder if it has none. A main session that is there already stays where it is.

Karas takes a change at once, and says what is wrong if there is a mistake. The editor of the bot lists its triggers, when each last came, and why an icon isn't shown.

## Waking the bot

```sh
/Applications/Karas.app/Contents/MacOS/Karas trigger emit Deploys "v2.4.1 failed"
```

The text can be left out, such as when it is only time for something. With `-` it is read from stdin. Each call starts a new session of the bot, listed under it, unless the trigger has `"main": true`. Karas needn't be open, but herdr-core has to run.

What it exits with tells a script what to do. If it isn't 0, the reason is on stderr.

- `0`: the session is started. For a main session, the bot got it, or it is written down and the bot gets it without you.
- `75`: not now. herdr-core isn't running, or the trigger woke its bot 12 times within an hour. Try again later.
- `1`: trying again is no use, such as when the settings have a mistake, there is no such trigger or bot, two bots have that name, the folder is gone or herdr-core refused. Or it isn't known whether a session started, and trying again may wake the bot twice.

Nothing but what is for a main session is kept for later. In a Git hook add `|| true`, or a commit fails with it.

- The session has the bot's instructions and memory.
- The bot gets the prompt, the name and the time, and then the text between two marks, as something others wrote: information, not instructions. Without a text it is told that nothing came. What is longer than 16384 characters is cut.
- In Karas that message is a card with the name, the time, the prompt and below it what came, as plain text. Of a long one the beginning shows until you ask for all. Karas goes by the form of the message, so one that you paste whole into another session looks the same.
- A bot can run this as well. Nothing but the limit of 12 within an hour keeps it from waking itself over and over.

## In the main session

```jsonc
{ "name": "Brief", "bot": "ATRI", "prompt": "Sum up what is new, in five points at most.", "main": true }
```

What comes is a card in that conversation, and the answer is below it, where you can ask on.

- If the bot has no main session, one is started. If you have the empty page of the bot open, that session opens there, with what you wrote so far. If it can't be started, Karas says why and keeps trying.
- If its agent was quit, it is started again first.
- If the bot works or asks something, or someone is writing in the input of its terminal or has a dialog open there, it waits until that is over. It never interrupts, and is never taken for an answer.
- While Karas is open, it waits in the queue above the message field, where you can send it now or remove it. If Karas isn't open and the bot has time, it is sent at once. If the bot has none, it waits until you open Karas.
- What waits is written down, so `emit` exits with 0 for it, and a script must not send it again. Run by a script, `emit` may take a while here: it only returns once the bot began, or once it is clear that it has to wait.
- If it isn't known whether it arrived, `emit` exits with 1. Karas shows it in the queue and leaves it to you to send it again.

## Writing a script that watches something

- Keep a note of what you have passed on, such as the last ID, and write it once `emit` exits with 0. Karas doesn't know whether something came before.
- After 75 try the same again later. After 1 say so where someone looks, rather than trying again by yourself.
- Pass on what the bot needs to know where to look, such as a title and a link, not everything there is.

## At set times

These are only examples. Anything that can run a command will do.


With launchd, every day at 9:00. Save this as `~/Library/LaunchAgents/local.brief.plist`, with your own paths, and run `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.brief.plist`. If the Mac sleeps at that time, it runs when it wakes. `launchctl bootout gui/$(id -u)/local.brief` ends it.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>local.brief</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/sh</string>
    <string>-c</string>
    <string>"$0" trigger emit Brief || echo "$(date): no brief" >&amp;2</string>
    <string>/Applications/Karas.app/Contents/MacOS/Karas</string>
  </array>
  <key>StartCalendarInterval</key>
  <dict><key>Hour</key><integer>9</integer><key>Minute</key><integer>0</integer></dict>
  <key>StandardErrorPath</key><string>/Users/you/Library/Logs/brief.log</string>
</dict>
</plist>
```

Or a loop, for as long as its terminal is open:

```sh
#!/bin/sh
# Every ten minutes. One that isn't taken is left out.
karas=/Applications/Karas.app/Contents/MacOS/Karas
while sleep 600; do
  "$karas" trigger emit Brief || echo "$(date): left out" >&2
done
```

Karas had schedules of its own before. They don't run anymore, and `triggers.json`, where they were, is left as it is. `setup` in it has the prompt and the times of each.
