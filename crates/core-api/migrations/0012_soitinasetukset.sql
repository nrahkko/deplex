-- Mediasoittimen profiiliasetukset (beta.33, päätös 2.11.2026: Asetukset → Mediasoitin). Rivi puuttuu =
-- oletukset (samat kuin ennen beta.33:a). Ääni- ja tekstityskieli viedään myös profiilin Jellyfin-käyttäjälle,
-- joka valitsee niiden mukaan oletusraidat (verkko ja TV). Laatu on laitekohtainen (selaimen localStorage).
create table profile_player (
    profile_id        uuid primary key references profile(id) on delete cascade,
    -- null = tiedoston oletusääniraita (alkuperäinen); muuten ISO 639-2 -koodi (fin, sme, swe, eng …)
    audio_lang        text check (audio_lang ~ '^[a-z]{3}$'),
    subtitle_lang     text not null default 'fin' check (subtitle_lang ~ '^[a-z]{3}$'),
    -- smart = vain kun puhe on muuta kieltä; always; forced = vain pakotetut; off
    subtitle_mode     text not null default 'smart' check (subtitle_mode in ('smart', 'always', 'forced', 'off')),
    autoplay_next     boolean not null default true,
    next_countdown_s  integer not null default 15 check (next_countdown_s between 5 and 60),
    subtitle_bg       text not null default 'box' check (subtitle_bg in ('none', 'shadow', 'box')),
    subtitle_color    text not null default 'white' check (subtitle_color in ('white', 'yellow')),
    updated_at        timestamptz not null default now()
);
