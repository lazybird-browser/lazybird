import { defineRouteMiddleware } from '@astrojs/starlight/route-data';

// Starlight titles a page "Page | Site". The home page's title is the site's, so it would say it twice.
export const onRequest = defineRouteMiddleware(({ locals }) => {
	const route = locals.starlightRoute;
	if (route.id !== '') return;
	const title = route.head.find((tag) => tag.tag === 'title');
	if (title) title.content = route.siteTitle;
});
