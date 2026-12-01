"""Testien yhteiset apuvälineet: ytimen uudelleenkäynnistys ja suora SQL testikantaan (vain kehitys)."""
import os
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def psql(sql=None, file=None):
    cmd = f"psql -d media -At -v ON_ERROR_STOP=1 -c \"{sql}\"" if sql else f"psql -d media -At -v ON_ERROR_STOP=1 -f {file}"
    out = subprocess.run(["su", "postgres", "-c", cmd], capture_output=True, text=True)
    return out.returncode, (out.stdout + out.stderr).strip()


def core(bin_path=None, extra_env=None):
    """Käynnistää ytimen uudelleen (testipalvelinten tila säilyy). `extra_env` lisää tai korvaa muuttujia."""
    env = dict(os.environ)
    if bin_path:
        env["YDIN_BIN"] = bin_path
    else:
        env.pop("YDIN_BIN", None)
    env.update(extra_env or {})
    out = subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], cwd=ROOT, capture_output=True, text=True, env=env)
    return "ydin valmis" in out.stdout
