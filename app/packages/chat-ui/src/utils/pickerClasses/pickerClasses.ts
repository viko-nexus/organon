export const PILL_TRIGGER_CLASS =
	"flex h-7 min-w-0 shrink cursor-pointer items-center gap-1.5 whitespace-nowrap rounded-lg px-2 text-[12px] text-foreground/80 outline-none transition-colors hover:bg-foreground/[0.07] hover:text-foreground focus-visible:ring-1 focus-visible:ring-ring data-[state=open]:bg-foreground/[0.07] data-[state=open]:text-foreground shell-next:rounded-md shell-next:hover:bg-fill-hover shell-next:data-[state=open]:bg-fill-hover";

/** The composer's quiet status-line pills with the chat look's composer part on. */
export const COMPOSER_PILL_LOOK_CLASS =
	"chat-composer:h-6 chat-composer:gap-1 chat-composer:rounded-md chat-composer:px-1.5 chat-composer:text-[11.5px] chat-composer:text-muted-foreground";

export const COMPOSER_CHEVRON_LOOK_CLASS = "chat-composer:hidden";

export const PILL_CHEVRON_CLASS =
	"size-3 shrink-0 opacity-60 transition-transform group-data-[state=open]:rotate-180";

/** Frosted picker panel shared by the composer's model and mode menus. */
export const MENU_PANEL_CLASS =
	"rounded-[0.875rem] border-border/80 bg-popover/85 shadow-lg backdrop-blur-2xl backdrop-saturate-150";

export const MENU_ROW_CLASS = "h-7 gap-2 rounded-[0.625rem] px-2 text-[13px]";

export const MENU_DESCRIPTION_CLASS = "text-[12px] leading-snug";
