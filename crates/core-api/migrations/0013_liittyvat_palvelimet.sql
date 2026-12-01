-- beta.34 (päätös 2.11.2026, A): omien kanavien liittyvät palvelimet. Toistokoe ja läpivienti
-- kirjaavat palvelimen, johon kanava ohjaa tai jolta palat tulevat (Pluto: jmp2.uk → ipv4.pluto.tv,
-- palat siloh-ns1.plutotv.net). Se hyväksytään kuten listan palvelin; `liittyy` = listan palvelin,
-- jonka kanavat sitä tarvitsevat (vain tiedoksi ylläpitäjälle).
alter table oma_palvelin
    add column liittyy text check (liittyy is null or length(liittyy) between 1 and 253);
