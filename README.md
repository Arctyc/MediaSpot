# MediaSpot

A desktop app for keeping track of your movies, TV shows, books, and video games.

Search for something, add it to your library, and MediaSpot fills in the cover art, description, release dates and other details for you. Everything is stored locally on your computer.

![TV Shows library view](docs/TV_example.png)
![TV show details page view](docs/Show_example.png)

## Features

- **Four categories:** Movies, TV Shows, Books and Video Games. Track current, completed, and upcoming media.
- **TV tracking:** Mark episodes as watched, see what to watch next, and track upcoming episodes.
- **Collections:** Media that belong together are automatically grouped into collections, with a collection page showing every entry and its status. You can also create custom collections.
- **Ratings:** Give each movie, show, book, or game a 1-10 star rating.
- **Discovery:** Your ratings and library contents influence a discovery feed for movies, tv, and video games. Books potentially coming later.
- **Stats:** See various insights on your preferences and habits.


## API keys

MediaSpot pulls its data from free third-party services. Some need a key or token, which you enter once under **Settings**. Keys are stored only in the app's local database on your computer.

| Category | Provider | Credentials needed | Where to get them |
| --- | --- | --- | --- |
| Movies | [TMDB](https://www.themoviedb.org/) | API key or Read Access Token | [themoviedb.org/settings/api](https://www.themoviedb.org/settings/api) |
| TV Shows | [TVMaze](https://www.tvmaze.com/) | None | |
| Books | [Hardcover](https://hardcover.app/) | API token | [hardcover.app/account/api](https://hardcover.app/account/api) |
| Video Games | [IGDB](https://www.igdb.com/) (via Twitch) | Client ID and Client Secret | [dev.twitch.tv/console/apps](https://dev.twitch.tv/console/apps) |

A category without its credentials can't search or fetch details, but the rest of the app keeps working, and you can still add entries manually.

### Getting each key

- **TMDB:** create a free account, then open Settings → API and request an API key. Either the API key or the Read Access Token works.
- **Hardcover:** create a free account and copy your token from the API page of your account settings.
- **IGDB:** IGDB is run by Twitch. Log in at the [Twitch developer console](https://dev.twitch.tv/console/apps) (two-factor authentication must be enabled on your Twitch account), register a new application with any name, set the OAuth redirect URL to `http://localhost` and the category to "Application Integration", then copy the **Client ID** and generate a **Client Secret**.

## Data sources

Data provided by TMDB, TVMaze, Hardcover, and IGDB with no affiliation.
