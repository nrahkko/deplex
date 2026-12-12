import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';
import { readFileSync } from 'node:fs';

// 0.31.0: selainpaketin oma versio (päivitysilmoitus: palvelin on päivitetty, sivu kannattaa ladata uudelleen).
const versio = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')).version as string;

export default defineConfig({
	plugins: [sveltekit()],
	define: { __DEPLEX_VERSION__: JSON.stringify(versio) },
	build: { target: 'es2020', sourcemap: false, reportCompressedSize: false },
	// 0.17.0: JASSUBin (ASS-tekstitykset) työntekijä on ES-moduuli.
	worker: { format: 'es' },
	server: {
		proxy: {
			'/api': 'http://127.0.0.1:8080',
			'/auth': 'http://127.0.0.1:8080',
			'/img': 'http://127.0.0.1:8080',
			'/stream': 'http://127.0.0.1:8080'
		}
	}
});
