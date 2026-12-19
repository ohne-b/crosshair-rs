# crosshair-rs community bot

The bot welcomes new members with a personal mention and banner. In the showcase channel, use `/showcase preset:<file.json>` or `/showcase code:<CS2 or VALORANT code>`. Each post includes a preview, a downloadable preset and compatible game codes. The bot keeps the submitted code and checks generated codes against the rendered design. Rejected uploads receive a private explanation.

## Run with Docker Compose

1. Create a Discord application in the [Developer Portal](https://discord.com/developers/applications). Under **Bot**, enable **Server Members Intent** and obtain the bot token.
2. Install the app in your server with the `bot` and `applications.commands` scopes. Grant **View Channel**, **Send Messages** and **Attach Files** in the welcome and showcase channels. Grant **Read Message History** in the showcase channel so **Try in Crosshair-RS** can refresh missing or expired links. A click that already includes a valid signed attachment needs no history lookup. Members need **Use Application Commands** in the showcase channel.
3. In Discord, enable **Developer Mode** and use **Copy ID** for the server and each channel. From this directory, copy `.env.example` to `.env` and fill in the required values. To enable both download posts, set `DOWNLOADS_CHANNEL_ID` to the ID of a dedicated text channel. Grant the bot **View Channel**, **Read Message History**, **Send Messages** and **Attach Files** there. The bot posts Clipp-RS first and Crosshair-RS second. If Crosshair-RS is already there, delete its old post after Clipp-RS appears. The bot recreates it below Clipp-RS on the next refresh. The bot refreshes the Windows installer links every five minutes. A prerelease appears only when it is newer than stable or no stable installer exists.
4. Start both services with `docker compose up --build -d`. Use `docker compose logs bot` to see when the slash command is registered.

The welcome number is the server's current member count. Showcase shows the resting crosshair for static presets. Animated presets show the target poses of active triggers (ADS, Fire and Movement) side by side at the same zoom. VALORANT imports use the primary profile. Build with Compose from the repository checkout so Docker can access the shared game-code converter. Presets with native text layers need outlined SVG text for Linux. The showcase worker runs offline, processes one upload at a time, and shares a local socket with the bot.

The [Clipp-RS logo notice](downloads/clipp-notice.txt) credits the original gear artwork. Manrope uses the [SIL Open Font License](assets/OFL.txt). The renderer artwork credits are in the [welcome notice](welcome/NOTICE.md) and [showcase notice](showcase/NOTICE.md).
