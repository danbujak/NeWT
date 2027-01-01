import '@testing-library/jest-dom/vitest';

// jsdom has no modal dialogs: opening one only needs to show it.
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
	this.open = true;
};
