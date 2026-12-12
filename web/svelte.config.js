import adapter from '@sveltejs/adapter-static';

/** @type {import('@sveltejs/kit').Config} */
const config = {
	kit: {
		adapter: adapter({ pages: 'build', assets: 'build', fallback: 'index.html', precompress: true, strict: true }),
		// SPA tarjoillaan mistä tahansa polusta: resurssit absoluuttisilla poluilla.
		paths: { relative: false },
		output: { preloadStrategy: 'modulepreload' },
		version: { pollInterval: 0 },
		// 0.28.0: service worker (matkalataukset) rekisteröidään vain, kun palvelin tarjoaa matkaversiot ja istunto on
		// selaimen (ei televisio, kioski, puhelin- eikä työpöytäsovellus); ks. lib/matka.svelte.ts.
		serviceWorker: { register: false }
	}
};

export default config;
