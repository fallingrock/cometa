"""Paint real egui screens for every language in a separate test process."""
import os
from pathlib import Path
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[1]
with tempfile.TemporaryDirectory(prefix="cometa-ui-") as work:
    for lang in ("es","en","fr","de","ru","ca","zh"):
        env = {**os.environ,"COMETA_HOME":work,"COMETA_UI_MATRIX":"1","COMETA_LANG":lang}
        print("UI",lang,flush=True)
        output = subprocess.run(["cargo","test","--locked","-p","cometa","--bin","cometa",
                                 "field_sizes_keep_home_pause_settings_and_log_clear"],
                                env=env,cwd=repo,text=True,encoding="utf-8",errors="replace",stdout=subprocess.PIPE)
        if output.returncode or "1 passed" not in output.stdout:
            raise RuntimeError(lang + "\n" + output.stdout)
