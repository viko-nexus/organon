import type { Meta, StoryObj } from "@storybook/react-vite";
import { fn } from "storybook/test";
import { CloudRepositoryRow } from "../CloudRepositoryRow";
import { CloudSection } from "./CloudSection";

const repositories = [
	"organon-sh/organon",
	"organon-sh/docs",
	"organon-sh/marketing-site",
	"organon-sh/relay",
	"organon-sh/sandbox-images",
	"organon-sh/agent-marketplace",
	"organon-sh/homebrew-tap",
];

const meta = {
	component: CloudSection,
	decorators: [
		(Story) => (
			<div className="w-80 bg-background p-6">
				<Story />
			</div>
		),
	],
	args: {
		title: "Repositories",
		children: (
			<CloudRepositoryRow fullName="organon-sh/organon" onOpen={fn()} />
		),
	},
} satisfies Meta<typeof CloudSection>;

export default meta;
type Story = StoryObj<typeof meta>;

export const OneRow: Story = {};

export const ManyRows: Story = {
	args: {
		children: repositories.map((fullName) => (
			<CloudRepositoryRow key={fullName} fullName={fullName} onOpen={fn()} />
		)),
	},
};

export const ManyRowsScrollable: Story = {
	args: {
		scrollable: true,
		children: repositories.map((fullName) => (
			<CloudRepositoryRow key={fullName} fullName={fullName} onOpen={fn()} />
		)),
	},
};

export const Empty: Story = {
	args: { children: null },
};
