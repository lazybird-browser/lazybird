import { defineRouteMiddleware } from '@astrojs/starlight/route-data';

export const onRequest = defineRouteMiddleware(({ locals, url }) => {
	const route = locals.starlightRoute;
	// Only the release notes and the Sync page have Starlight's docs layout, and the top bar links to both. So there is
	// nothing to list in a sidebar yet.
	if (/^\/(release-notes|sync)(\/|$)/.test(url.pathname)) route.hasSidebar = false;
	// The table of contents of the release notes has only the page's title in it.
	if (url.pathname.startsWith('/release-notes')) route.toc = undefined;
	// Starlight titles a page "Page | Site". The home page's title is the site's, so it would say it twice.
	if (route.id !== '') return;
	const title = route.head.find((tag) => tag.tag === 'title');
	if (title) title.content = route.siteTitle;
});
