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

## How it keeps sign-ins private

- Each code holds a new key made by that Foyer. It is in the part of the address after `#`, which browsers don't send to the server.
- The page encrypts what is typed (ECDH P-256, HKDF-SHA-256, AES-256-GCM) before sending it. The Worker holds the encrypted message until Foyer collects it, or for 10 minutes at most. Foyer's answer goes back the same way.
- After the first message, Foyer only listens to that phone.
- The page itself has to be trusted: whoever can change this Worker could change what it does. Protect the Cloudflare account and this repository with two-step sign-in.

## Try it on your computer

`npm install`, then `npm test` (runs the Worker locally), or `npm run dev` and start Foyer with `FOYER_SETUP_URL=http://localhost:8787`.
