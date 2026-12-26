// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import catppuccin from '@catppuccin/starlight';
import starlightChangelogs from 'starlight-changelogs';

// https://astro.build/config
export default defineConfig({
	site: 'https://lazybirdbrowser.com',
	integrations: [
		starlight({
			title: 'Lazybird',
			plugins: [
				catppuccin({
					dark: {
						flavor: 'frappe',
						accent: 'red',
					},
					light: {
						flavor: 'latte',
						accent: 'red',
					},
				}),
				starlightChangelogs(),
			],
			favicon: '/lazybird-circle.svg',
			components: {
				Hero: './src/components/Hero.astro',
				SiteTitle: './src/components/SiteTitle.astro',
				MarkdownContent: './src/components/MarkdownContent.astro',
				SocialIcons: './src/components/SocialIcons.astro',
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
