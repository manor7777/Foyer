# Foyer's phone sign-in page

The page behind the QR code on Foyer's sign-in screen. You scan the code, type your server and sign-in on the phone, and Foyer signs in.

It is one Cloudflare Worker (`foyer-setup`) and fits the free plan. The page is in `public/`, the code that passes messages on is `src/index.js`, and Foyer's half is `crates/core/src/pair.rs` and `crates/app/src/setup.rs`.

## Put it on Cloudflare

From the dashboard, connected to GitHub, so that it updates itself when this folder changes:

1. Sign in at <https://dash.cloudflare.com> and open **Workers & Pages** (under *Compute*). If it asks you to pick a `workers.dev` name, do: it becomes part of the address.
2. Choose **Create**, then **Import a repository** (it may be called *Continue with GitHub*). Allow Cloudflare to see this repository only.
3. Pick the repository and set:

   | Setting | Value |
   |---|---|
   | Project name | `foyer-setup` (must match `wrangler.jsonc`) |
   | Production branch | `main` |
   | Build command | leave empty |
   | Deploy command | `npx wrangler deploy` |
   | Root directory or Path (may be under *Advanced settings*) | `setup-page` |

4. Choose **Save and Deploy**. The address looks like `https://foyer-setup.<your name>.workers.dev`.
5. Open it. It should say *Scan the code in Foyer*.
6. Afterwards, in the Worker's **Settings > Builds**, set the build watch path to `setup-page/*`, so that changes to the app don't rebuild it.

Or from a computer with Node.js: `cd setup-page`, `npm install`, `npx wrangler login`, `npm run deploy`.

## Tell Foyer the address

Set `SETUP_URL` in `crates/core/src/pair.rs`. While it is empty, Foyer shows no code. To try an address without building, start Foyer with the environment variable `FOYER_SETUP_URL` set to it.

Keep the address once a release uses it: installed copies go on asking there.

## Fill in the requests site for your own server (optional)

If you run Jellyseerr beside your media server, the page can fill in its address. Once someone enters your server, the *Requests* section goes away and Foyer signs in there too, with the same details. The addresses stay in your Cloudflare account, not in this repository.

This is for a requests site that takes the media server's own login (Jellyseerr can sign people in with their Emby or Jellyfin account). If its login is different, signing in to the media server still works, and Foyer asks for the other login under *Requests*.

1. On Cloudflare, open the Worker, then **Settings > Variables and Secrets**. (Not the variables under *Builds*: the page can't see those.)
2. Choose **Add** and set the type to **Secret**.
3. Name it `REQUESTS`. For the value, put your server, `=` and your requests site:

   ```
   emby.example.com = https://requests.example.com
   ```

   For more than one server, put a comma or a new line between them. A port on the server's name is ignored.
4. Choose **Deploy**.

Nobody can ask for the list. The page sends a scrambled form (SHA-256) of the server's name, and the Worker answers only if that server is listed. Someone who already knows your server's name can find out its requests site this way, and people who sign in see it in Foyer's settings.

It works for Emby and Jellyfin servers. With Plex and Emby Connect there is no server address to go by, so nothing is filled in.

## How it keeps sign-ins private

- Each code holds a new key made by that Foyer. It is in the part of the address after `#`, which browsers don't send to the server.
- The page encrypts what is typed (ECDH P-256, HKDF-SHA-256, AES-256-GCM) before sending it. The Worker holds the encrypted message until Foyer collects it, or for 10 minutes at most. Foyer's answer goes back the same way.
- After the first message, Foyer only listens to that phone.
- The page itself has to be trusted: whoever can change this Worker could change what it does. Protect the Cloudflare account and this repository with two-step sign-in.

## Try it on your computer

`npm install`, then `npm test` (runs the Worker locally), or `npm run dev` and start Foyer with `FOYER_SETUP_URL=http://localhost:8787`.
