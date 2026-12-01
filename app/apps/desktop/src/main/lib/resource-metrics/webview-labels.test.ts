import { describe, expect, it } from "bun:test";
import { webviewLabel } from "./webview-labels";

describe("webviewLabel", () => {
	it("names the feature by its session and the page by its host", () => {
		expect(
			webviewLabel(
				"/x/Partitions/messages-whatsapp-1",
				"https://web.whatsapp.com/",
			),
		).toBe("messages · web.whatsapp.com");
		expect(
			webviewLabel("/x/Partitions/organon-links", "https://example.com/a?b"),
		).toBe("link · example.com");
		expect(
			webviewLabel("/x/Partitions/browser", "https://github.com/viko-nexus"),
		).toBe("browser · github.com");
		expect(webviewLabel(null, "about:blank")).toBe("browser · about");
		expect(
			webviewLabel("/x/Partitions/browser", "file:///Users/x/secret.html"),
		).toBe("browser · file");
		expect(webviewLabel("/x/Partitions/nine-router-signin", "not a url")).toBe(
			"nine-router-signin · page",
		);
	});
});
