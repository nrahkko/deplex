// 0.10.0: kehitysideat ja välitys kehittäjille. Englanti ja suomi; muut kielet saavat englannin, kunnes ne on käännetty.
import { locale } from '../i18n';

const en = {
	menu: 'Suggest an idea',
	title: 'An idea for Deplex',
	intro: 'What would make Deplex better for you? Your administrator sees ideas and can pass them on to the developers.',
	topic: 'What is it about? (optional)',
	topics: {
		katselu: 'Watching',
		suora_tv: 'Live TV',
		profiilit: 'Profiles and family',
		kirjastot: 'Libraries and search',
		sovellukset: 'TV and phone apps',
		yllapito: 'Administration',
		muu: 'Something else'
	} as Record<string, string>,
	label: 'Your idea',
	placeholder: 'For example: I would like to …',
	empty: 'Write your idea first.',
	send: 'Send idea',
	thanks: 'Thank you for the idea!',
	thanksNote: 'Your administrator sees it under Administration → Tasks.',
	tabBugs: 'Bug reports',
	tabIdeas: 'Ideas',
	ideasIntro: 'Ideas from the people using this server. Pass good ones on to the developers.',
	noneIdeas: 'No ideas yet.',
	forward: 'Send to the developers',
	forwarded: (when: string) => `Sent to the developers ${when}`,
	forwardTitle: 'Send to the developers',
	forwardIntro:
		'This opens a ready-made issue on GitHub in a new tab. Names, titles, addresses and identifiers have been left out, but read the text: remove anything private before you submit it with your own GitHub account. Nothing is sent from Deplex.',
	forwardOpen: 'Open on GitHub',
	fields: { what: 'What happened', details: 'Technical details', idea: 'The idea', area: 'Area', version: 'Version' } as Record<string, string>,
	forwardFailed: 'The issue could not be prepared.',
	cancel: 'Cancel'
};

type IdeaDict = typeof en;

const fi: IdeaDict = {
	menu: 'Kehitysidea',
	title: 'Kehitysidea Deplexiin',
	intro: 'Mikä tekisi Deplexistä sinulle paremman? Ylläpitäjä näkee ideat ja voi välittää ne kehittäjille.',
	topic: 'Mitä se koskee? (vapaaehtoinen)',
	topics: {
		katselu: 'Katselu',
		suora_tv: 'Suora TV',
		profiilit: 'Profiilit ja perhe',
		kirjastot: 'Kirjastot ja haku',
		sovellukset: 'TV- ja puhelinsovellus',
		yllapito: 'Ylläpito',
		muu: 'Jokin muu'
	},
	label: 'Ideasi',
	placeholder: 'Esimerkiksi: toivoisin, että …',
	empty: 'Kirjoita ensin ideasi.',
	send: 'Lähetä idea',
	thanks: 'Kiitos ideasta!',
	thanksNote: 'Ylläpitäjä näkee sen kohdassa Ylläpito → Tehtävät.',
	tabBugs: 'Vikailmoitukset',
	tabIdeas: 'Kehitysideat',
	ideasIntro: 'Tämän palvelimen käyttäjien ideat. Välitä hyvät eteenpäin kehittäjille.',
	noneIdeas: 'Ei vielä ideoita.',
	forward: 'Lähetä kehittäjille',
	forwarded: (when: string) => `Lähetetty kehittäjille ${when}`,
	forwardTitle: 'Lähetä kehittäjille',
	forwardIntro:
		'Tämä avaa uuteen välilehteen valmiin GitHub-ilmoituksen. Nimet, nimikkeet, osoitteet ja tunnisteet on jätetty pois, mutta lue teksti: poista kaikki yksityinen ennen kuin lähetät sen omalla GitHub-tunnuksellasi. Deplex ei lähetä mitään.',
	forwardOpen: 'Avaa GitHubissa',
	fields: { what: 'Mitä tapahtui', details: 'Tekniset tiedot', idea: 'Idea', area: 'Aihe', version: 'Versio' },
	forwardFailed: 'Ilmoitusta ei voitu valmistella.',
	cancel: 'Peruuta'
};

const dicts: Partial<Record<string, IdeaDict>> = { en, fi };
export const ti: IdeaDict = dicts[locale] ?? en;
