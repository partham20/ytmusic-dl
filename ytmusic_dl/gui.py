"""Tiny Tk window: paste a Spotify/YouTube link, pick format and bitrate, press Download."""

import threading
import tkinter as tk
from tkinter import filedialog, ttk

from . import config
from .core import BITRATE_PRESETS, FORMATS, OptionError, Settings, download


def main():
    root = tk.Tk()
    root.title("ytmusic-dl")
    url, fmt, br = tk.StringVar(), tk.StringVar(value="mp3"), tk.StringVar(value="best")
    out = tk.StringVar(value=".")

    def row(r, label, widget):
        ttk.Label(root, text=label).grid(row=r, column=0, sticky="w", padx=6, pady=3)
        widget.grid(row=r, column=1, sticky="ew", padx=6, pady=3)

    row(0, "Link or search", ttk.Entry(root, textvariable=url, width=60))
    row(1, "Format", ttk.Combobox(root, textvariable=fmt, values=list(FORMATS), state="readonly"))
    row(2, "Bitrate (kbps)", ttk.Combobox(root, textvariable=br, values=BITRATE_PRESETS))
    folder = ttk.Frame(root)
    ttk.Entry(folder, textvariable=out, width=48).pack(side="left", fill="x", expand=True)
    ttk.Button(folder, text="Browse", command=lambda: out.set(filedialog.askdirectory() or out.get())).pack(side="left")
    row(3, "Save to", folder)
    log = tk.Text(root, height=14, width=80)
    log.grid(row=5, column=0, columnspan=2, padx=6, pady=6)

    def say(msg):
        root.after(0, lambda: (log.insert("end", msg + "\n"), log.see("end")))

    class Logger:
        debug = info = warning = error = staticmethod(say)

    def run():
        sp = config.load()["spotify"]
        s = Settings(url=url.get().strip(), fmt=fmt.get(), bitrate=br.get(), outdir=out.get(),
                     spotify_client_id=sp.get("client_id"), spotify_client_secret=sp.get("client_secret"),
                     extra={"logger": Logger()})
        try:
            code = download(s, log=say)
            say("Done." if code == 0 else "Finished, some tracks failed (see above).")
        except OptionError as e:
            say(f"error: {e}")
        root.after(0, lambda: btn.config(state="normal"))

    def start():
        btn.config(state="disabled")
        threading.Thread(target=run, daemon=True).start()

    btn = ttk.Button(root, text="Download", command=start)
    btn.grid(row=4, column=1, sticky="e", padx=6)
    root.columnconfigure(1, weight=1)
    root.mainloop()


if __name__ == "__main__":
    main()
