import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import { Bar, Button, Checkbox, Dialog, Menu, Segmented } from "./controls";
import { Icon } from "./Icon";

function Opener() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>Open it</button>
      {open && (
        <Dialog title="Settings" onClose={() => setOpen(false)}>
          <button>Inside</button>
        </Dialog>
      )}
    </>
  );
}

test("Dialog is labelled, closes on Esc and returns focus to the opener", async () => {
  const user = userEvent.setup();
  render(<Opener />);
  const opener = screen.getByRole("button", { name: "Open it" });
  await user.click(opener);
  const dialog = screen.getByRole("dialog", { name: "Settings" });
  expect(dialog).toHaveAttribute("aria-modal", "true");
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(opener).toHaveFocus();
});

test("Dialog keeps Tab inside", async () => {
  const user = userEvent.setup();
  render(
    <Dialog title="T" onClose={() => {}}>
      <button>One</button>
    </Dialog>,
  );
  for (let i = 0; i < 5; i++) {
    await user.tab();
    expect(screen.getByRole("dialog")).toContainElement(document.activeElement as HTMLElement);
  }
});

const SEG = [
  { value: "a", label: "A" },
  { value: "b", label: "B" },
];

test("Dialog wraps Tab past a trailing Segmented whose last option is unselected", async () => {
  const user = userEvent.setup();
  render(
    <Dialog title="T" onClose={() => {}}>
      <button>First</button>
      <Segmented label="S" value="a" onChange={() => {}} options={SEG} />
    </Dialog>,
  );
  const dialog = screen.getByRole("dialog");
  // Focus starts on the close button, then First, then the selected radio.
  for (let i = 0; i < 6; i++) {
    await user.tab();
    expect(dialog).toContainElement(document.activeElement as HTMLElement);
  }
});

test("Dialog wraps Shift+Tab before a leading Segmented whose first option is unselected", async () => {
  const user = userEvent.setup();
  render(
    <Dialog title="T" onClose={() => {}}>
      <Segmented label="S" value="b" onChange={() => {}} options={SEG} />
    </Dialog>,
  );
  const dialog = screen.getByRole("dialog");
  for (let i = 0; i < 6; i++) {
    await user.tab({ shift: true });
    expect(dialog).toContainElement(document.activeElement as HTMLElement);
  }
});

test("Segmented moves with ArrowRight", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  render(
    <Segmented
      label="Mode"
      value="a"
      onChange={onChange}
      options={[
        { value: "a", label: "A" },
        { value: "b", label: "B" },
      ]}
    />,
  );
  expect(screen.getByRole("radiogroup", { name: "Mode" })).toBeInTheDocument();
  await user.click(screen.getByRole("radio", { name: "A" }));
  onChange.mockClear();
  await user.keyboard("{ArrowRight}");
  expect(onChange).toHaveBeenCalledWith("b");
});

test("a disabled Checkbox ignores clicks", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  render(<Checkbox checked={false} disabled onChange={onChange} label="Keep" />);
  await user.click(screen.getByRole("checkbox", { name: "Keep" }));
  expect(onChange).not.toHaveBeenCalled();
});

test("an enabled Checkbox reports the new value", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  render(<Checkbox checked={false} onChange={onChange} label="Keep" />);
  await user.click(screen.getByRole("checkbox", { name: "Keep" }));
  expect(onChange).toHaveBeenCalledWith(true);
});

test("Menu items are reached with ArrowDown and run with Enter", async () => {
  const user = userEvent.setup();
  const first = vi.fn();
  const second = vi.fn();
  render(
    <Menu
      label="Mode"
      items={[
        { label: "Mirror", onSelect: first },
        { label: "Update", onSelect: second },
      ]}
    />,
  );
  await user.click(screen.getByRole("button", { name: "Mode" }));
  expect(screen.getByRole("menu")).toBeInTheDocument();
  await user.keyboard("{ArrowDown}{Enter}");
  expect(second).toHaveBeenCalledTimes(1);
  expect(first).not.toHaveBeenCalled();
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Menu closes on Esc", async () => {
  const user = userEvent.setup();
  render(<Menu label="Mode" items={[{ label: "Mirror", onSelect: () => {} }]} />);
  await user.click(screen.getByRole("button", { name: "Mode" }));
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Button passes native props through", async () => {
  const user = userEvent.setup();
  const onClick = vi.fn();
  render(
    <Button variant="primary" onClick={onClick}>
      Compare
    </Button>,
  );
  await user.click(screen.getByRole("button", { name: "Compare" }));
  expect(onClick).toHaveBeenCalled();
});

test("Bar clamps its fraction", () => {
  render(<Bar fraction={1.7} />);
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "100");
});

test("Icon renders an 18px svg", () => {
  const { container } = render(<Icon name="check" />);
  const svg = container.querySelector("svg")!;
  expect(svg).toHaveAttribute("width", "18");
  expect(svg).toHaveAttribute("stroke-width", "1.5");
});

test("holding Enter changes a Checkbox once", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  render(<Checkbox checked={false} onChange={onChange} label="Keep" />);
  screen.getByRole("checkbox").focus();
  await user.keyboard("[Enter>3/]");
  expect(onChange).toHaveBeenCalledTimes(1);
});

test("holding Enter on a Menu opens it without choosing anything", async () => {
  const user = userEvent.setup();
  const onSelect = vi.fn();
  render(<Menu label="Choose" items={[{ label: "Keep left's", onSelect }]} />);
  screen.getByRole("button", { name: "Choose" }).focus();
  await user.keyboard("[Enter>3/]");
  expect(screen.getByRole("menu")).toBeInTheDocument();
  expect(onSelect).not.toHaveBeenCalled();
});

test("an unavailable Checkbox takes the focus but not clicks", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  render(<Checkbox checked={false} unavailable="Why not." onChange={onChange} label="Keep" />);
  const box = screen.getByRole("checkbox");
  await user.tab();
  expect(box).toHaveFocus();
  await user.click(box);
  expect(onChange).not.toHaveBeenCalled();
  expect(box).toHaveAccessibleDescription("Why not.");
});
