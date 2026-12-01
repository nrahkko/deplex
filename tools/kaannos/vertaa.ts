// Pohjoissaamen tarkistustaulukko (beta.29): avain | suomi | saame (luonnos). Ajetaan esbuildilla:
//   npx esbuild tools/kaannos/vertaa.ts --bundle --platform=node --outfile=/tmp/vertaa.js && node /tmp/vertaa.js
import { fi } from '../../web/src/lib/i18n';
import { se } from '../../web/src/lib/i18n/se';

function nayta(v: unknown): string {
	if (typeof v === 'function')
		return String(v)
			.replace(/\\x([0-9a-fA-F]{2})|\\u([0-9a-fA-F]{4})/g, (_, x, u) => String.fromCharCode(parseInt(x ?? u, 16)))
			.replace(/\s+/g, ' ')
			.replace(/\|/g, '\\|');
	if (Array.isArray(v)) return v.join(' / ');
	return String(v).replace(/\|/g, '\\|');
}

const rivit: string[] = [];
function kay(polku: string, pohja: Record<string, unknown>, osa: Record<string, unknown>): void {
	for (const [k, v] of Object.entries(osa)) {
		const p = pohja?.[k];
		if (v && typeof v === 'object' && !Array.isArray(v) && p && typeof p === 'object') kay(`${polku}${k}.`, p as Record<string, unknown>, v as Record<string, unknown>);
		else rivit.push(`| \`${polku}${k}\` | ${nayta(p)} | ${nayta(v)} |`);
	}
}
kay('', fi as unknown as Record<string, unknown>, se as unknown as Record<string, unknown>);
console.log(rivit.join('\n'));
console.error(`${rivit.length} riviä`);
