## Lazybird's website

This is the public website of Lazybird, made with Astro and Starlight. The landing page is
`src/content/docs/index.mdx`, and `src/components/` overrides Starlight's hero and site title, which also
holds the top bar's Download, Release notes and Sync links. The Sync page, `src/content/docs/sync.md`, follows the
README of the `lazybird-sync` repository: change both together. The About page is
`src/content/docs/about.md`, and `src/components/SocialIcons.astro` adds its link and Report an issue to the right
of the top bar.
`src/pages/downloads.astro` lists the files of the newest
GitHub release, which `src/releases.ts` reads when the site is built: a new release shows after the next build.
The release notes pages at `/release-notes/` are made from the GitHub releases' notes by the `starlight-changelogs`
plugin, set up in `src/content.config.ts`, also when the site is built.

- Run pnpm through mise (`mise run website:…`, or `mise exec -- pnpm …`), which has the pinned
  version.
- `pnpm format` formats with Prettier, and `pnpm check` checks the formatting and runs
  `astro check`. Prettier leaves `.mdx` files out, since it breaks the indentation inside
  components: keep their indentation to tabs by hand.
- `astro check` needs TypeScript 6; it refuses TypeScript 7.
- Put images in `src/assets/` and show them with `astro:assets`' `<Image>`, which makes smaller
  copies at build time.

## Development

When starting the dev server, use background mode:

```
astro dev --background
```

Manage the background server with `astro dev stop`, `astro dev status`, and `astro dev logs`.

## Documentation

Full documentation: https://docs.astro.build

Consult these guides before working on related tasks:

- [Adding pages, dynamic routes, or middleware](https://docs.astro.build/en/guides/routing/)
- [Working with Astro components](https://docs.astro.build/en/basics/astro-components/)
- [Using React, Vue, Svelte, or other framework components](https://docs.astro.build/en/guides/framework-components/)
- [Adding or managing content](https://docs.astro.build/en/guides/content-collections/)
- [Adding styles or using Tailwind](https://docs.astro.build/en/guides/styling/)
- [Supporting multiple languages](https://docs.astro.build/en/guides/internationalization/)
