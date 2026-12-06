import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [sveltekit()],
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
