// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import starlightChangelogs from 'starlight-changelogs';

// https://astro.build/config
export default defineConfig({
	integrations: [
		starlight({
			title: 'Lazybird',
			plugins: [starlightChangelogs()],
			favicon: '/lazybird-circle.svg',
			components: {
				Hero: './src/components/Hero.astro',
				SiteTitle: './src/components/SiteTitle.astro',
				MarkdownContent: './src/components/MarkdownContent.astro',
			},
			pagefind: false,
			customCss: ['./src/styles/release-notes.css'],
			routeMiddleware: './src/routeData.ts',
			social: [
				{ icon: 'github', label: 'GitHub', href: 'https://github.com/lazybird-browser/lazybird' },
			],
		}),
	],
});
