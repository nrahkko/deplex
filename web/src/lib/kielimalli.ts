// 0.39.1: kielimallin virheet käyttäjän kielellä. Palvelin palauttaa koodin (ei suomenkielistä tekstiä).
import { ApiError } from './api';
import { t } from './i18n';

/** Mallin virhekoodi (`timeout`, `key`, …) tai epäonnistunut pyyntö → käännetty teksti. */
export function kielimalliVirhe(e: unknown): string {
	if (typeof e === 'string') return t.kielimalli.errors[e] ?? t.kielimalli.error;
	if (e instanceof ApiError && e.status === 429) return t.kielimalli.tooMany;
	return t.kielimalli.error;
}
