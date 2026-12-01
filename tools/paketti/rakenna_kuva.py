#!/usr/bin/env python3
"""Rakentaa media-ytimen konttikuvan ilman Docker-palvelua.

Tulos on `docker save` -muotoinen arkisto (docker-archive), jonka palvelin lataa
komennolla `docker load -i deplex-<versio>.tar.gz`. Kuva on minimaalinen:
ei komentotulkkia eikä paketinhallintaa, vain

  /deplex                       ytimen ohjelma (Rust, release)
  /lib/x86_64-linux-gnu/*           glibc, libm, libgcc_s ja dynaaminen lataaja
  /app/web/                         käyttöliittymä (SvelteKit, valmiiksi pakattu)
  /app/epg_hakemisto.tsv            omien kanavien opashakemisto (beta.35, --hakemisto)
  /etc/passwd, /etc/group           käyttäjä media (10001)
  /etc/nsswitch.conf                /etc/hosts ennen DNS:ää (extra_hosts toimii)
  /etc/ssl/certs/ca-certificates.crt  julkiset CA-juuret (rustls native-roots; oma CA: SSL_CERT_FILE)
  /tmp                              väliaikaistiedostot
  /data                             kirjoitettava datakansio (uid 10001): salaisuudet, velhon tila

Arkisto on toistettava: sama syöte tuottaa saman tiivisteen (SOURCE_DATE_EPOCH).

Käyttö:
  python3 tools/paketti/rakenna_kuva.py --binary target/release/deplex \\
      --web web/build --version 0.1.0-beta.1 --out dist/
"""
import argparse
import gzip
import hashlib
import io
import json
import os
import subprocess
import tarfile
import time

LIBDIR = "lib/x86_64-linux-gnu"
UID = 10001


def real(path):
    return os.path.realpath(path)


def shared_libs(binary):
    """Ohjelman tarvitsemat jaetut kirjastot ldd:n mukaan (polku kehityskoneella)."""
    out = subprocess.run(["ldd", binary], check=True, capture_output=True, text=True).stdout
    libs = {}
    for line in out.splitlines():
        line = line.strip()
        if "=>" in line:
            name, rest = line.split("=>", 1)
            path = rest.split("(")[0].strip()
            if path:
                libs[name.strip()] = path
        elif line.startswith("/"):
            path = line.split("(")[0].strip()
            libs[os.path.basename(path)] = path
    return libs


class Layer:
    def __init__(self, mtime):
        self.buf = io.BytesIO()
        self.tar = tarfile.open(fileobj=self.buf, mode="w", format=tarfile.PAX_FORMAT)
        self.mtime = mtime
        self.dirs = set()

    def _info(self, name, kind, mode, size=0, linkname="", uid=0):
        ti = tarfile.TarInfo(name)
        ti.type = kind
        ti.mode = mode
        ti.size = size
        ti.mtime = self.mtime
        ti.uid = ti.gid = uid
        ti.uname = ti.gname = "root" if uid == 0 else "media"
        ti.linkname = linkname
        return ti

    def dir(self, name, mode=0o755, uid=0):
        parts = name.strip("/").split("/")
        for i in range(1, len(parts) + 1):
            d = "/".join(parts[:i])
            if d not in self.dirs:
                self.dirs.add(d)
                last = i == len(parts)
                self.tar.addfile(self._info(d, tarfile.DIRTYPE, mode if last else 0o755, uid=uid if last else 0))

    def file(self, name, data, mode=0o644):
        parent = os.path.dirname(name)
        if parent:
            self.dir(parent)
        self.tar.addfile(self._info(name, tarfile.REGTYPE, mode, len(data)), io.BytesIO(data))

    def symlink(self, name, target):
        parent = os.path.dirname(name)
        if parent:
            self.dir(parent)
        self.tar.addfile(self._info(name, tarfile.SYMTYPE, 0o777, linkname=target))

    def close(self):
        self.tar.close()
        return self.buf.getvalue()


def build(args):
    mtime = int(os.environ.get("SOURCE_DATE_EPOCH", "0")) or int(time.time())
    layer = Layer(mtime)

    # Ohjelma ja sen kirjastot.
    layer.file("deplex", open(args.binary, "rb").read(), 0o755)
    libs = shared_libs(args.binary)
    loader = None
    for soname, path in sorted(libs.items()):
        data = open(real(path), "rb").read()
        if soname.startswith("ld-linux"):
            loader = soname
        layer.file(f"{LIBDIR}/{soname}", data, 0o755)
    if not loader:
        raise SystemExit("dynaamista lataajaa ei löytynyt ldd:n tulosteesta")
    layer.symlink(f"lib64/{loader}", f"/{LIBDIR}/{loader}")

    # Käyttäjä, nimipalvelu, väliaikaishakemisto.
    layer.file("etc/passwd", f"root:x:0:0:root:/:/sbin/nologin\nmedia:x:{UID}:{UID}:media:/nonexistent:/sbin/nologin\n".encode())
    layer.file("etc/group", f"root:x:0:\nmedia:x:{UID}:\n".encode())
    layer.file("etc/nsswitch.conf", b"hosts: files dns\n")
    # TLS-juuret: webpki-juuret on käännetty ohjelmaan, mutta native-roots lukee lisäksi tämän tiedoston
    # (tai SSL_CERT_FILE:n osoittaman), jotta asentaja voi lisätä oman CA:n esim. sisäiselle OIDC-palvelimelle.
    ca = args.ca_bundle or "/etc/ssl/certs/ca-certificates.crt"
    if os.path.exists(ca):
        layer.file("etc/ssl/certs/ca-certificates.crt", open(ca, "rb").read())
    else:
        print(f"varoitus: CA-nippua {ca} ei löydy, kuva luottaa vain käännettyihin webpki-juuriin")
    layer.dir("tmp", 0o1777)
    # Kirjoitettava datakansio (DEPLEX_DATA_DIR): ytimen käyttäjän omistama, jotta Docker antaa
    # uudelle nimetylle levylle saman omistajan (muuten root-omisteinen levy estäisi kirjoituksen).
    layer.dir("data", 0o700, uid=UID)

    # Käyttöliittymä.
    count = 0
    for root, dirs, files in os.walk(args.web):
        dirs.sort()
        rel_root = os.path.relpath(root, args.web)
        target_root = "app/web" if rel_root == "." else f"app/web/{rel_root}"
        layer.dir(target_root)
        for f in sorted(files):
            layer.file(f"{target_root}/{f}", open(os.path.join(root, f), "rb").read())
            count += 1
    if count == 0 or not os.path.exists(os.path.join(args.web, "index.html")):
        raise SystemExit("käyttöliittymän index.html puuttuu: aja ensin npm run build")

    # beta.35: omien kanavien opashakemisto (iptv-org:n kanavaluettelo, tools/epg/hakemisto.py).
    if args.hakemisto:
        data = open(args.hakemisto, "rb").read()
        if not data.startswith(b"# iptv-org/epg"):
            raise SystemExit("opashakemisto ei ala otsakkeella '# iptv-org/epg'")
        layer.dir("app")
        layer.file("app/epg_hakemisto.tsv", data)

    layer_tar = layer.close()
    diff_id = "sha256:" + hashlib.sha256(layer_tar).hexdigest()
    created = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(mtime))

    config = {
        "architecture": "amd64",
        "os": "linux",
        "created": created,
        "config": {
            "User": f"{UID}:{UID}",
            "Entrypoint": ["/deplex"],
            "WorkingDir": "/",
            "Env": ["DEPLEX_STATIC_DIR=/app/web", "DEPLEX_LISTEN=0.0.0.0:8080", "SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt"],
            "ExposedPorts": {"8080/tcp": {}},
            "Healthcheck": {
                "Test": ["CMD", "/deplex", "healthcheck"],
                "Interval": 30_000_000_000,
                "Timeout": 5_000_000_000,
                "StartPeriod": 20_000_000_000,
                "Retries": 3,
            },
            "Labels": {
                "org.opencontainers.image.title": "deplex",
                "org.opencontainers.image.description": "Deplex: self-hosted family media server on top of Jellyfin (accounts, profiles, PIN, UI)",
                "org.opencontainers.image.version": args.version,
                "org.opencontainers.image.licenses": "AGPL-3.0-only",
                "org.opencontainers.image.created": created,
            },
        },
        "rootfs": {"type": "layers", "diff_ids": [diff_id]},
        "history": [{"created": created, "created_by": "tools/paketti/rakenna_kuva.py"}],
    }
    config_bytes = json.dumps(config, sort_keys=True, separators=(",", ":")).encode()
    config_digest = hashlib.sha256(config_bytes).hexdigest()
    layer_dir = diff_id.split(":")[1]
    tag = f"deplex:{args.version}"
    manifest = [{"Config": f"{config_digest}.json", "RepoTags": [tag], "Layers": [f"{layer_dir}/layer.tar"]}]

    os.makedirs(args.out, exist_ok=True)
    out_path = os.path.join(args.out, f"deplex-{args.version}.tar.gz")
    outer = io.BytesIO()
    with tarfile.open(fileobj=outer, mode="w", format=tarfile.PAX_FORMAT) as t:
        def add(name, data):
            ti = tarfile.TarInfo(name)
            ti.size = len(data)
            ti.mtime = mtime
            ti.mode = 0o644
            t.addfile(ti, io.BytesIO(data))

        add(f"{config_digest}.json", config_bytes)
        add(f"{layer_dir}/layer.tar", layer_tar)
        add("manifest.json", json.dumps(manifest, separators=(",", ":")).encode())
        add("repositories", json.dumps({"deplex": {args.version: layer_dir}}).encode())
    with open(out_path, "wb") as f:
        with gzip.GzipFile(fileobj=f, mode="wb", mtime=mtime, compresslevel=9) as gz:
            gz.write(outer.getvalue())

    digest = hashlib.sha256(open(out_path, "rb").read()).hexdigest()
    with open(out_path + ".sha256", "w") as f:
        f.write(f"{digest}  {os.path.basename(out_path)}\n")
    print(f"kuva:      {tag}")
    print(f"tiedosto:  {out_path} ({os.path.getsize(out_path) / 1e6:.1f} Mt)")
    print(f"sha256:    {digest}")
    print(f"kuvan id:  sha256:{config_digest}")
    print(f"kerros:    {len(layer_tar) / 1e6:.1f} Mt, {count} käyttöliittymätiedostoa, kirjastot: {', '.join(sorted(libs))}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--binary", required=True)
    ap.add_argument("--web", required=True)
    ap.add_argument("--version", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--ca-bundle", default=None, help="PEM-nippu kuvaan (oletus /etc/ssl/certs/ca-certificates.crt)")
    ap.add_argument("--hakemisto", help="crates/core-api/assets/epg_hakemisto.tsv (beta.35)")
    build(ap.parse_args())
