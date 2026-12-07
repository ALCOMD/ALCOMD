import { invoke, isTauri } from "@tauri-apps/api/core";
import React, { useEffect } from "react";
import ReactDOM from "react-dom/client";

import { App } from "./App";
import "./styles.css";

function DesktopApp() {
    useEffect(() => {
        if (!isTauri()) return;

        // Reveal after the shell is committed, independently of the first Core response.
        const surface = getComputedStyle(document.documentElement).backgroundColor;
        const rgb = /^rgb\((\d+), (\d+), (\d+)\)$/.exec(surface);
        const background = rgb ? [Number(rgb[1]), Number(rgb[2]), Number(rgb[3])] : null;
        void invoke("gui_reveal_main_window", { background }).catch((error: unknown) => {
            console.error("Could not reveal the main window", error);
        });
    }, []);

    return <App />;
}

const root = document.getElementById("root");

if (root === null) {
    throw new Error("Missing #root element");
}

ReactDOM.createRoot(root).render(
    <React.StrictMode>
        <DesktopApp />
    </React.StrictMode>
);
