import { createRoot } from "react-dom/client";
import App from "./App";
import "./i18n";
import "./index.css";

const rootElement = document.getElementById("root");

if (!rootElement) {
	throw new Error("Root element not found");
}

// Swap the inline index.html boot spinner out once React owns the root.
rootElement.querySelector("[data-asteryggdrasil-boot-loading]")?.remove();

createRoot(rootElement).render(<App />);
