import { createRoot } from "react-dom/client";

import { DesktopList } from "../../src/DesktopList";
import "../../src/styles.css";

const columns = [{ key: "name", header: "Name" }];
const rows = Array.from({ length: 60 }, (_, index) => ({ key: String(index), cells: [`Item ${index}`] }));

createRoot(document.getElementById("root")!).render(
    <main>
        <div style={{ height: 160 }}>
            <DesktopList label="Internal" columns={columns} rows={rows} />
        </div>
        <DesktopList label="Page" columns={columns} rows={rows} scrollMode="page" />
    </main>
);
