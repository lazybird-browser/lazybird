import { defineCollection } from 'astro:content';
import { docsLoader } from '@astrojs/starlight/loaders';
import { docsSchema } from '@astrojs/starlight/schema';
import { changelogsLoader } from 'starlight-changelogs/loader';

export const collections = {
	docs: defineCollection({ loader: docsLoader(), schema: docsSchema() }),
	changelogs: defineCollection({
		loader: changelogsLoader([
			{
				provider: 'github',
				base: 'release-notes',
				title: 'Release notes',
				owner: 'lazybird-browser',
				repo: 'lazybird',
				// Builds that share an address, as CI's do, soon reach GitHub's limit for requests without a token.
				token: process.env.GITHUB_TOKEN,
				pagefind: false,
				process: ({ title }) => title.replace(/^v/, ''),
			},
		]),
	}),
};
