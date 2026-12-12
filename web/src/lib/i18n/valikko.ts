// 0.20.0: yläpalkin ryhmät (Koti · Elokuvat · Videot · Sarjat · Musiikki · Kuvat; palaute 7.12.2026).
// Muut kielet saavat englannin, ellei niille ole omaa riviä.
import { locale } from '../i18n';

type ValikkoDict = {
	elokuvat: string;
	videot: string;
	sarjat: string;
	musiikki: string;
	musiikkiKirjasto: string;
	kuvat: string;
	avaa: (nimi: string) => string;
};

const en: ValikkoDict = {
	elokuvat: 'Films',
	videot: 'Videos',
	sarjat: 'Series',
	musiikki: 'Music',
	musiikkiKirjasto: 'Music library',
	kuvat: 'Photos',
	avaa: (nimi) => `${nimi}: open the list`
};

const fi: ValikkoDict = {
	elokuvat: 'Elokuvat',
	videot: 'Videot',
	sarjat: 'Sarjat',
	musiikki: 'Musiikki',
	musiikkiKirjasto: 'Musiikkikirjasto',
	kuvat: 'Kuvat',
	avaa: (nimi) => `${nimi}: avaa lista`
};

const sv: ValikkoDict = { ...en, elokuvat: 'Filmer', videot: 'Videor', sarjat: 'Serier', musiikki: 'Musik', musiikkiKirjasto: 'Musikbibliotek', kuvat: 'Foton', avaa: (n) => `${n}: öppna listan` };
const nb: ValikkoDict = { ...en, elokuvat: 'Filmer', videot: 'Videoer', sarjat: 'Serier', musiikki: 'Musikk', musiikkiKirjasto: 'Musikkbibliotek', kuvat: 'Bilder', avaa: (n) => `${n}: åpne listen` };
const de: ValikkoDict = { ...en, elokuvat: 'Filme', videot: 'Videos', sarjat: 'Serien', musiikki: 'Musik', musiikkiKirjasto: 'Musikbibliothek', kuvat: 'Fotos', avaa: (n) => `${n}: Liste öffnen` };
const zh: ValikkoDict = { ...en, elokuvat: '电影', videot: '视频', sarjat: '剧集', musiikki: '音乐', musiikkiKirjasto: '音乐库', kuvat: '照片', avaa: (n) => `${n}：打开列表` };

// Davvisámegiella: luonnoskäännökset (12.12.2026), sanasto tarkistettu.
const se: ValikkoDict = {
	elokuvat: "Filmmat",
	videot: "Videot",
	sarjat: "Ráiddut",
	musiikki: "Musihkka",
	musiikkiKirjasto: "Musihkkarájus",
	kuvat: "Govat",
	avaa: (nimi) => `${nimi}: raba listtu`
};

const dicts: Partial<Record<string, ValikkoDict>> = { en, fi, sv, nb, de, zh, se };
export const tv: ValikkoDict = dicts[locale] ?? en;
