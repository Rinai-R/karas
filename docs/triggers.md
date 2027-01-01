# Triggers

A trigger has a script wake a bot. Karas only knows which bot, and what it is to do; when that happens, and why, is up to the script. It can run from cron or launchd, a Git hook, CI on this Mac, or a loop in a terminal.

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

Karas takes a change at once, and says what is wrong if there is a mistake. The editor of the bot lists its triggers and when each last came.

## Waking the bot

```sh
/Applications/Karas.app/Contents/MacOS/Karas trigger emit Deploys "v2.4.1 failed"
```

The text can be left out, such as when it is only time for something. With `-` it is read from stdin. Each call starts a new session of the bot, listed under it. Karas needn't be open, but herdr-core has to run.

It exits with 0 once the session is started. Otherwise it says why on stderr and exits with 1: the settings have a mistake, there is no such trigger or bot, two bots have that name, the folder of the bot is gone, herdr-core isn't running or refused, or the trigger woke its bot 12 times within an hour. Nothing is kept for later, so whether to try again is up to the script. If it says that it isn't known whether a session started, one may have, and trying again may wake the bot twice. In a Git hook add `|| true`, or a commit fails with it.

- The session starts in the folder of the bot's main session, or in your home folder if it has none. It has the bot's instructions and memory.
- The bot gets the prompt, the name and the time, and then the text between two marks, as something others wrote: information, not instructions. Without a text it is told that nothing came. What is longer than 16384 characters is cut.
- In Karas that message is a card with the name, the time, the prompt and below it what came, as plain text. Of a long one the beginning shows until you ask for all. Karas goes by the form of the first message of a session, so one that you paste there whole looks the same.
- A bot can run this as well. Nothing but the limit of 12 within an hour keeps it from waking itself over and over.

## At set times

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
