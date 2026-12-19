<script lang="ts">
	// Omat viivakuvakkeet (24 × 24). Ei ulkoista kuvakekirjastoa.
	let { name, size = '1.2em', label }: { name: string; size?: string; label?: string } = $props();

	const paths: Record<string, string> = {
		play: 'M7 4.8v14.4a1 1 0 0 0 1.5.86l11.2-7.2a1 1 0 0 0 0-1.72L8.5 3.94A1 1 0 0 0 7 4.8Z',
		download: 'M12 4.5v10M7.5 10.5 12 15l4.5-4.5M5 19.5h14',
		// 1.6: puuttuva jakso (ympyrä ja huutomerkki).
		puuttuu: 'M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16ZM12 8v5M12 16v.4',
		pause: 'M7 4h3.4v16H7zM13.6 4H17v16h-3.4z',
		back: 'M15 5l-7 7 7 7',
		chevronRight: 'M9 5l7 7-7 7',
		chevronLeft: 'M15 5l-7 7 7 7',
		search: 'M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13Zm4.8 11.3L20 20',
		// 1.2: kirjaston suodattimet (suppilo).
		filter: 'M4 5h16l-6.2 7.4V18l-3.6 1.8v-7.4Z',
		settings:
			'M12 8.6a3.4 3.4 0 1 1 0 6.8 3.4 3.4 0 0 1 0-6.8ZM19.4 13.5l1.6 1.2-1.9 3.3-1.9-.7a7.6 7.6 0 0 1-2 1.2L15 20.5h-3.8l-.3-2a7.6 7.6 0 0 1-2-1.2l-1.9.7-1.9-3.3 1.6-1.2a7.6 7.6 0 0 1 0-2.4L5 9.9l1.9-3.3 1.9.7a7.6 7.6 0 0 1 2-1.2l.3-2H15l.3 2a7.6 7.6 0 0 1 2 1.2l1.9-.7L21 9.9l-1.6 1.2a7.6 7.6 0 0 1 0 2.4Z',
		fullscreen: 'M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5',
		fullscreenExit: 'M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5',
		subtitles: 'M3.5 6h17v12h-17zM7 11h4M13 11h4M7 14.5h7M16 14.5h1',
		audio: 'M9 18V6l10-2v12M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Zm10-2a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z',
		volume: 'M4 9.5h3.5L12 5.5v13l-4.5-4H4zM15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11',
		volumeMute: 'M4 9.5h3.5L12 5.5v13l-4.5-4H4zM16 9.5l5 5M21 9.5l-5 5',
		check: 'M5 12.5l4.5 4.5L19 7.5',
		trailer: 'M3.5 5.5h17v13h-17zM10 9.2v5.6l4.8-2.8Z',
		// 1.5: kohtaukset (kuvalista: pikkukuva ja rivit).
		kohtaukset: 'M3.5 5h7v5h-7zM13.5 6h7M13.5 9h5M3.5 14h7v5h-7zM13.5 15h7M13.5 18h5',
		wish: 'M12 4.5l2.3 4.7 5.2.8-3.8 3.6.9 5.1L12 16.3l-4.6 2.4.9-5.1-3.8-3.6 5.2-.8Z',
		heart: 'M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.4a4.3 4.3 0 0 1 7.5 2.4C19.5 15.4 12 20 12 20Z',
		// 1.4: omat arviot (peukku ylös ja alas; kaksi peukkua kerroksina alla) ja yksityisyys (kilpi).
		peukkuYlos: 'M3.5 10.5H7V20H3.5Z M7 10.5L10.7 4.2C11.3 3.2 12.9 3.5 13 4.7L13.1 9.5H18.4C19.6 9.5 20.5 10.6 20.2 11.8L18.9 18.6C18.7 19.4 18 20 17.1 20H7',
		peukkuAlas: 'M3.5 13.5H7V4H3.5Z M7 13.5L10.7 19.8C11.3 20.8 12.9 20.5 13 19.3L13.1 14.5H18.4C19.6 14.5 20.5 13.4 20.2 12.2L18.9 5.4C18.7 4.6 18 4 17.1 4H7',
		kilpi: 'M12 3.5l7 2.8v5.2c0 4.4-3 7.7-7 9-4-1.3-7-4.6-7-9V6.3Z',
		lock: 'M7 11V8a5 5 0 0 1 10 0v3M5.5 11h13v9h-13z',
		plus: 'M12 5v14M5 12h14',
		close: 'M6 6l12 12M18 6L6 18',
		rewind: 'M4 12a8 8 0 1 0 2.4-5.7M4 4v4h4M10.2 9.5v5M13 9.5h2.4v5H13z',
		forward: 'M20 12a8 8 0 1 1-2.4-5.7M20 4v4h-4M8.6 9.5h2.2l-1.4 2h.4a1.5 1.5 0 0 1 0 3H8.6M13 9.5h2.4v5H13z',
		backspace: 'M9 5h11v14H9l-6-7zM12 9.5l5 5M17 9.5l-5 5',
		logout: 'M14 5H5v14h9M10 12h10M17 9l3 3-3 3',
		user: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8ZM4.5 20a7.5 7.5 0 0 1 15 0',
		grid: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
		// 0.32.2: ylläpidolle oma kuvake (palvelinkaappi); ruudukko on Palvelut-valikon.
		palvelin: 'M4 5h16v6H4zM4 13h16v6H4zM7.5 8h.01M7.5 16h.01M11 8h5M11 16h5',
		// 1.15 / 0.33.0: matkaversio (laukku): katsottavaksi ilman verkkoa.
		matka: 'M4 8h16v11H4zM9 8V5.5h6V8M4 13h16',
		// 0.33.0: Palvelimen asetukset (liukusäätimet; ratas on omien asetusten kuvake).
		saatimet: 'M4 7h9M17 7h3M4 12h3M11 12h9M4 17h11M19 17h1M15 5v4M9 10v4M17 15v4',
		// beta.59: asetusten osiot (perhe, tilastot).
		users: 'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7ZM2.5 20a6.5 6.5 0 0 1 13 0M16 4.3a3.5 3.5 0 0 1 0 6.4M18 14.2a6.5 6.5 0 0 1 3.5 5.8',
		chart: 'M4 20h16M7 16v-5M12 16V6M17 16v-8',
		// beta.69: Live (ylläpito): sykekäyrä.
		live: 'M3 12h4l2.5-6.5 5 13 2.5-6.5h4',
		home: 'M4 11l8-6.5 8 6.5M6 9.5V20h12V9.5',
		film: 'M4 5h16v14H4zM8 5v14M16 5v14M4 9.5h4M4 14.5h4M16 9.5h4M16 14.5h4',
		tv: 'M3.5 6.5h17v11h-17zM8.5 21h7M12 17.5V21',
		edit: 'M5 19h3.5L19 8.5 15.5 5 5 15.5zM13.5 7l3.5 3.5',
		trash: 'M5 7h14M10 7V4.5h4V7M7 7l1 13h8l1-13',
		next: 'M6 5v14l10-7zM18 5v14',
		// 0.41.0: edellinen jakso ja luvut (edellinen/seuraava luku).
		previous: 'M18 5v14L8 12zM6 5v14',
		chapterPrev: 'M20 12H9M13 8l-4 4 4 4M5 5v14',
		chapterNext: 'M4 12h11M11 8l4 4-4 4M19 5v14',
		// Musiikki
		skipNext: 'M5 5.6v12.8a.8.8 0 0 0 1.24.67l9.6-6.4a.8.8 0 0 0 0-1.34l-9.6-6.4A.8.8 0 0 0 5 5.6ZM17.2 5h2v14h-2z',
		skipPrev: 'M19 5.6v12.8a.8.8 0 0 1-1.24.67l-9.6-6.4a.8.8 0 0 1 0-1.34l9.6-6.4A.8.8 0 0 1 19 5.6ZM4.8 5h2v14h-2z',
		shuffle: 'M4 7h3.2c4.6 0 4.6 10 9.2 10H20M4 17h3.2c1.5 0 2.5-1.1 3.3-2.7M13.5 9.7c.8-1.6 1.8-2.7 3.3-2.7H20M17.6 4.6 20 7l-2.4 2.4M17.6 14.6 20 17l-2.4 2.4',
		queue: 'M4 6h16M4 11h16M4 16h9M16 13.8v6.4l4.4-3.2z',
		// Palvelut (moduulit)
		kuvat: 'M4 5.5h16v13H4zM4 15.5l4.5-4.5 4 4 2.5-2.5 5 5M15.6 9.2h.01',
		pilvi: 'M7.2 18.5h10.3a4 4 0 0 0 .5-7.97 6 6 0 0 0-11.5 1.47A3.3 3.3 0 0 0 7.2 18.5Z',
		tekoaly: 'M11 3.5l1.7 4.8 4.8 1.7-4.8 1.7L11 16.5l-1.7-4.8L4.5 10l4.8-1.7ZM18 14.5l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8Z',
		pelit: 'M8 8.5h8a4.5 4.5 0 0 1 4.4 5.5l-.6 2.7a2 2 0 0 1-3.4.9L14.5 15.5h-5l-1.9 2.1a2 2 0 0 1-3.4-.9l-.6-2.7A4.5 4.5 0 0 1 8 8.5ZM8.5 11.2v3M7 12.7h3M15.4 12h.01M17.2 13.6h.01',
		musiikki: 'M9 18V6l10-2v12M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Zm10-2a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z',
		ulos: 'M14 4.5h5.5V10M19.5 4.5l-8 8M18 14v5.5H4.5V6H10',
		// Suora TV ja televisio
		cast: 'M3.5 9V6h17v12h-6.5M3.5 12.5a6.5 6.5 0 0 1 6.5 6.5M3.5 15.8a3.2 3.2 0 0 1 3.2 3.2M3.6 19h.01',
		record: 'M12 6.2a5.8 5.8 0 1 1 0 11.6 5.8 5.8 0 0 1 0-11.6Z',
		series: 'M8.5 7.2a4.8 4.8 0 1 1 0 9.6 4.8 4.8 0 0 1 0-9.6ZM14.8 7.6a4.8 4.8 0 0 1 0 8.8M18.2 8.6a4.8 4.8 0 0 1 0 6.8',
		guide: 'M4 5h16v14H4zM4 10h16M9.5 10v9M15 10v9',
		// Vikailmoitus (beta.12): ötökkä
		// 1.3: uutuusilmoitukset.
		bell: 'M12 4a5 5 0 0 0-5 5v3.3c0 .8-.3 1.6-.8 2.3L5 16.5h14l-1.2-1.9a4.3 4.3 0 0 1-.8-2.3V9a5 5 0 0 0-5-5ZM10 19.2a2.1 2.1 0 0 0 4 0',
		bug: 'M12 8.5a4.5 5.5 0 1 1 0 11 4.5 5.5 0 0 1 0-11ZM9.5 8.8a2.5 2.5 0 0 1 5 0M12 11.2v8.2M10.6 6.7 9.2 4.6M13.4 6.7l1.4-2.1M7.8 12H4.5M7.7 15.5 4.6 17M8.9 10 6.3 8.2M16.2 12h3.3M16.3 15.5l3.1 1.5M15.1 10l2.6-1.8',
		idea: 'M9.5 18h5M10 21h4M12 3a6 6 0 0 0-3.6 10.8c.7.6 1.1 1.4 1.1 2.2h5c0-.8.4-1.6 1.1-2.2A6 6 0 0 0 12 3Z',
		chevronUp: 'M5 15l7-7 7 7',
		chevronDown: 'M5 9l7 7 7-7'
	};
	const filled = new Set(['play', 'pause', 'next', 'previous', 'skipNext', 'skipPrev', 'record']);
	// 1.4: kerroksittaiset kuvakkeet (kaksi peukkua: takimmainen ääriviivana, etummainen täytettynä).
	const kerrokset: Record<string, { d: string; taytetty?: boolean }[]> = {
		peukkuKaksi: [
			{ d: 'M1.43 6.28H4.05V13.4H1.43Z M4.05 6.28L6.82 1.55C7.28 0.8 8.48 1.02 8.55 1.93L8.62 5.53H12.6C13.5 5.53 14.18 6.35 13.95 7.25L12.97 12.35C12.82 12.95 12.3 13.4 11.63 13.4H4.05' },
			{ d: 'M8.82 13.28H11.45V20.4H8.82Z M11.45 13.28L14.22 8.55C14.68 7.8 15.88 8.03 15.95 8.93L16.02 12.53H20C20.9 12.53 21.57 13.35 21.35 14.25L20.38 19.35C20.22 19.95 19.7 20.4 19.03 20.4H11.45', taytetty: true }
		]
	};
</script>

<svg
	viewBox="0 0 24 24"
	width={size}
	height={size}
	aria-hidden={label ? undefined : 'true'}
	role={label ? 'img' : undefined}
	aria-label={label}
	fill={filled.has(name) ? 'currentColor' : 'none'}
	stroke={filled.has(name) ? 'none' : 'currentColor'}
	stroke-width="1.8"
	stroke-linecap="round"
	stroke-linejoin="round"
>
	{#if kerrokset[name]}
		{#each kerrokset[name] as k, i (i)}
			<path d={k.d} fill={k.taytetty ? 'currentColor' : 'none'} />
		{/each}
	{:else}
		<path d={paths[name] ?? ''} />
	{/if}
</svg>
