/**
 * Nuolinäppäinnavigointi televisiota ja kaukosäädintä varten.
 *
 * Nuolinäppäin siirtää kohdistuksen lähimpään kohdistettavaan elementtiin
 * siihen suuntaan. Tekstikentissä, liukusäätimissä ja valintalistoissa
 * nuolet toimivat tavalliseen tapaan. Takaisin-näppäin (Escape, Backspace
 * tekstikentän ulkopuolella, TV:n Back) palaa edelliseen näkymään.
 */

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';
const KEEP_ARROWS = new Set(['INPUT', 'SELECT', 'TEXTAREA']);

type Dir = 'ArrowUp' | 'ArrowDown' | 'ArrowLeft' | 'ArrowRight';

function visible(el: Element): boolean {
	const r = el.getBoundingClientRect();
	if (r.width === 0 || r.height === 0) return false;
	const style = getComputedStyle(el);
	return style.visibility !== 'hidden' && style.display !== 'none';
}

function candidates(scope: ParentNode): HTMLElement[] {
	return Array.from(scope.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
		(el) => visible(el) && !el.closest('[inert]') && el.dataset.nav !== 'ohita'
	);
}

/** Ensimmäinen kohdistus: näkymän pääpainike, muuten ensimmäinen sisällön kohde. */
function initial(scope: ParentNode, all: HTMLElement[]): HTMLElement | undefined {
	const preferred = scope.querySelector<HTMLElement>('[data-autofocus]');
	if (preferred && all.includes(preferred)) return preferred;
	const main = scope.querySelector('main');
	return all.find((el) => main?.contains(el)) ?? all[0];
}

function score(from: DOMRect, to: DOMRect, dir: Dir): number | null {
	const fx = from.left + from.width / 2;
	const fy = from.top + from.height / 2;
	const tx = to.left + to.width / 2;
	const ty = to.top + to.height / 2;
	const dx = tx - fx;
	const dy = ty - fy;
	let main: number;
	let cross: number;
	switch (dir) {
		case 'ArrowRight':
			if (to.left < from.right - 4 && dx <= 0) return null;
			main = Math.max(0, to.left - from.right);
			cross = Math.abs(dy);
			break;
		case 'ArrowLeft':
			if (to.right > from.left + 4 && dx >= 0) return null;
			main = Math.max(0, from.left - to.right);
			cross = Math.abs(dy);
			break;
		case 'ArrowDown':
			if (to.top < from.bottom - 4 && dy <= 0) return null;
			main = Math.max(0, to.top - from.bottom);
			cross = Math.abs(dx);
			break;
		case 'ArrowUp':
			if (to.bottom > from.top + 4 && dy >= 0) return null;
			main = Math.max(0, from.top - to.bottom);
			cross = Math.abs(dx);
			break;
	}
	return main + cross * 2.2;
}

export function moveFocus(dir: Dir, scope: ParentNode = document): boolean {
	const active = document.activeElement as HTMLElement | null;
	const all = candidates(scope);
	if (!active || active === document.body || !all.includes(active)) {
		const first = initial(scope, all);
		first?.focus();
		first?.scrollIntoView({ block: 'nearest' });
		return !!first;
	}
	const from = active.getBoundingClientRect();
	// Sivuttain liikutaan vain samalla "rivillä" (pystysuunnassa päällekkäiset kohteet).
	// Rivin päässä nuoli ei hyppää toiselle riville, kuten television valikoissa yleensä.
	const horizontal = dir === 'ArrowLeft' || dir === 'ArrowRight';
	let best: HTMLElement | null = null;
	let bestScore = Infinity;
	for (const el of all) {
		if (el === active) continue;
		const r = el.getBoundingClientRect();
		if (horizontal && !(r.top < from.bottom - 2 && r.bottom > from.top + 2)) continue;
		const s = score(from, r, dir);
		if (s !== null && s < bestScore) {
			bestScore = s;
			best = el;
		}
	}
	if (best) {
		best.focus({ preventScroll: false });
		best.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
		return true;
	}
	return false;
}

/** Television selaimet, joissa kaukosäätimen Takaisin tulee Backspace-näppäimenä. */
const TV_UA = /\b(SmartTV|Smart-TV|Tizen|Web0S|WebOS|NetCast|BRAVIA|Philips|Viera|Roku|AFT[A-Z]?|Chromecast|Android TV|GoogleTV|HbbTV|VIDAA)\b/i;

/** beta.43.2 (B4): Backspace on "takaisin" vain television selaimessa; työpöydällä se jää selaimen omaksi. */
export function isTvBrowser(): boolean {
	return typeof navigator !== 'undefined' && TV_UA.test(navigator.userAgent);
}

/** Asentaa näppäinkuuntelijan. Palauttaa poistofunktion. */
export function installSpatialNav(onBack: () => void): () => void {
	const tv = isTvBrowser();
	const handler = (e: KeyboardEvent) => {
		if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
		const target = e.target as HTMLElement | null;
		if (target?.closest('[data-keys="oma"]')) return;
		const tag = target?.tagName ?? '';
		if (e.key === 'Escape' || e.key === 'GoBack' || e.key === 'BrowserBack' || (tv && e.key === 'Backspace' && !KEEP_ARROWS.has(tag))) {
			if (document.querySelector('dialog[open]')) return;
			e.preventDefault();
			onBack();
			return;
		}
		if (!['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(e.key)) return;
		if (KEEP_ARROWS.has(tag) && !(tag === 'INPUT' && (target as HTMLInputElement).type === 'checkbox')) return;
		// beta.43.2 (B4): avoinna olevan valikon sisällä nuolet pysyvät valikossa (eivät hyppää sen taakse).
		const menu = target?.closest('[role="menu"]') as HTMLElement | null;
		const scope = menu ?? (document.querySelector('dialog[open]') as HTMLElement | null) ?? document;
		if (moveFocus(e.key as Dir, scope)) e.preventDefault();
		else if (menu) e.preventDefault();
	};
	window.addEventListener('keydown', handler);
	return () => window.removeEventListener('keydown', handler);
}
