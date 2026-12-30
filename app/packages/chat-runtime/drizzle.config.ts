import { defineConfig } from "drizzle-kit";

export default defineConfig({
	schema: "./src/db/schema/schema.ts",
	out: "../../../app-rs/crates/host/chat-migrations",
	dialect: "sqlite",
});
