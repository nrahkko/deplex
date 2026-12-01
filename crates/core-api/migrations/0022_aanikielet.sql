-- Ääniraidan kielijärjestys (beta.43.4, pyyntö 7.11.2026: "oletuksissa 1. suomi ja 2. englanti … perusasetuksena kaikilla
-- käyttäjillä"; A1: jo valittu kieli säilyy ensimmäisenä).
--
-- audio_lang2 = toinen ääniraidan kieli. NULL = oletus (englanti), 'none' = ei toista kieltä. Samalla audio_lang:n NULL
-- tarkoittaa nyt oletusta suomi ja 'orig' tiedoston omaa oletusta (ennen beta.43.4:ää NULL = tiedoston oletus).
-- Vanha ydin (beta.43.3) ei tunne saraketta, mutta kieltäytyy käynnistymästä kantaan, jossa migraatio 22 on kirjattuna:
-- paluu vaatii deploy/0022_aanikielet_peruutus.sql:n.
alter table profile_player add column audio_lang2 text;
alter table profile_player add constraint profile_player_audio_lang2_check check (audio_lang2 ~ '^[a-z]{3}$' or audio_lang2 = 'none');
-- 'orig' (tiedoston oletus) on nelikirjaiminen: vanha tarkistus sallii vain kolmikirjaimiset koodit.
alter table profile_player drop constraint profile_player_audio_lang_check;
alter table profile_player add constraint profile_player_audio_lang_check check (audio_lang ~ '^[a-z]{3}$' or audio_lang = 'orig');
