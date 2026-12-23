# Lazybird website

The Lazybird website, built with [Astro](https://astro.build/) and
[Starlight](https://starlight.astro.build/). It is a static site, served by a Cloudflare Worker
(`wrangler.jsonc`).

Run the commands from this directory, or with mise from the repository root:

| Command           | mise task        | What it does                                      |
| ----------------- | ---------------- | ------------------------------------------------- |
| `pnpm install`    |                  | Installs the dependencies                         |
| `pnpm dev`        | `website:dev`    | Starts the dev server at `localhost:4321`         |
| `pnpm format`     | `website:fmt`    | Formats the code with Prettier                    |
| `pnpm check`      | `website:check`  | Checks the formatting and the types               |
| `pnpm build`      |                  | Builds the site into `dist/`                      |
| `pnpm preview`    |                  | Builds the site and serves it as Cloudflare would |
| `pnpm run deploy` | `website:deploy` | Builds the site and deploys it to Cloudflare      |

`pnpm deploy` is a pnpm command of its own; use `pnpm run deploy`.
