import type { Item } from './types';

/**
 * Sarjan seuraava katsottava jakso jaksolistasta (järjestyksessä):
 * kesken jäänyt jakso, muuten viimeksi katsotun jälkeinen, muuten ensimmäinen
 * katsomaton, muuten ensimmäinen. Erikoisjaksot (kausi 0) ohitetaan, ellei
 * sarjassa ole muuta.
 */
export function pickEpisode(all: Item[]): Item | undefined {
	const regular = all.filter((e) => e.seasonNumber !== 0);
	const list = regular.length ? regular : all;
	const resume = list.find((e) => !e.userData?.played && (e.userData?.positionTicks ?? 0) > 0);
	if (resume) return resume;
	let lastPlayed = -1;
	list.forEach((e, i) => {
		if (e.userData?.played) lastPlayed = i;
	});
	return list[lastPlayed + 1] ?? list.find((e) => !e.userData?.played) ?? list[0];
}

export function isResumable(item: Item | undefined): boolean {
	return !!item && !item.userData?.played && (item.userData?.positionTicks ?? 0) > 0;
}
