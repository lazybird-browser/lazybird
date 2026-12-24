import { defineRouteMiddleware } from '@astrojs/starlight/route-data';

const releaseNotes = `${import.meta.env.BASE_URL.replace(/\/$/, '')}/release-notes`;

export const onRequest = defineRouteMiddleware(({ locals, url }) => {
	const route = locals.starlightRoute;
	// The release notes are the only pages with Starlight's docs layout. There is nothing else to list in a sidebar
	// yet, and their table of contents has only the page's title in it.
	if (url.pathname.startsWith(releaseNotes)) {
		route.hasSidebar = false;
		route.toc = undefined;
	}
	// Starlight titles a page "Page | Site". The home page's title is the site's, so it would say it twice.
	if (route.id !== '') return;
	const title = route.head.find((tag) => tag.tag === 'title');
	if (title) title.content = route.siteTitle;
});
