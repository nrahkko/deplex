import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [sveltekit()],
	build: { target: 'es2020', sourcemap: false, reportCompressedSize: false },
	server: {
		proxy: {
			'/api': 'http://127.0.0.1:8080',
			'/auth': 'http://127.0.0.1:8080',
			'/img': 'http://127.0.0.1:8080',
			'/stream': 'http://127.0.0.1:8080'
		}
	}
});
