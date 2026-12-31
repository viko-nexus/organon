import { defineConfig } from "drizzle-kit";

export default defineConfig({
	schema: "./src/db/schema.ts",
	out: "../../../app-rs/crates/host/host-migrations",
	dialect: "sqlite",
});
