import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ProviderCardActions } from "@/components/providers/ProviderCardActions";
import type { CardPresentation } from "@/components/providers/presentation";
import { isPoolRowId } from "@/types/pool";

/**
 * 投影行的菜单底部说的不是「删除」（D-10 / T-37b）。
 *
 * **为什么这些用例不住在 `tests/components/ProviderCardActions.test.tsx` 里**：那份文件
 * 是上游的，动它就得登记成第 9 个受控触点（守卫会红着告诉你，这次就是它抓出来的）。
 * 而这几条断言要的是「我们传进去的那个 prop 让同一颗菜单换了说法」——在自有文件里
 * import 同一个组件就能证，不必去别人家加行。**这是零触点版，不是退让版**：
 * 组件、props、渲染路径完全一样，只是宿主文件换了。
 *
 * 本文件不注册我们自己的 bundle，所以 `t()` 退回内联的 `defaultValue`——断言因此两种
 * 都认（裸键 / 英文默认值），免得将来 bundle 挂上来的时候这里莫名红一次。
 */

const POOL_ROW_ID = "pool-0f2b1c3d4e5f67890123456789abcdef";
const EMPTY: CardPresentation = { buttons: [], chips: [], menuItems: [] };

async function openMenu(providerId?: string, presentation = EMPTY) {
  const user = userEvent.setup();
  const onDelete = vi.fn();
  render(
    <ProviderCardActions
      providerName="Pooled Relay"
      providerId={providerId}
      presentation={presentation}
      onEdit={vi.fn()}
      onDelete={onDelete}
      onDuplicate={vi.fn()}
    />,
  );
  await user.click(
    screen.getByRole("button", { name: "providerCard.action.more" }),
  );
  const menu = await screen.findByRole("menu");
  return { user, menu, onDelete };
}

describe("投影行那张卡的菜单（D-10 / T-37b）", () => {
  it("把销毁那一款换成「收回」，并带着那句凭据还在池里", async () => {
    const { menu } = await openMenu(POOL_ROW_ID);
    const item = menu.querySelector('[data-pool-unassign="true"]');
    expect(item, "池的行必须打得上这个标记").toBeTruthy();
    expect(item!.textContent).toMatch(/unassign/i);
    expect(item!.textContent).toMatch(
      /credential stays in the pool|pool\.card\.unassignHint/,
    );
    // 不是红色那一款（FR-6：收回永远不画成垃圾桶）
    expect(item!.className).not.toContain("text-danger-text");
    expect(menu.textContent).not.toContain("common.delete");
  });

  it("底部那一条点下去只报一次 onDelete（App 那边才分流到 pool_unassign）", async () => {
    const { user, menu, onDelete } = await openMenu(POOL_ROW_ID);
    const items = within(menu).getAllByRole("menuitem");
    // 收回排在最末（菜单底部），上面那些是上游本来就有的项（这里 `onDuplicate` 给了一颗）
    const unassign = items[items.length - 1];
    expect(unassign).toHaveAttribute("data-pool-unassign", "true");
    await user.click(unassign);
    expect(onDelete).toHaveBeenCalledTimes(1);
    // 别的项没被顺手藏掉：我们只换底部那一条的说法
    expect(menu.textContent).toContain("provider.duplicate");
  });

  it("别的行仍是上游那条红色「删除」，连「正在使用中」的原因一起留着", async () => {
    const { menu } = await openMenu(undefined, {
      ...EMPTY,
      deleteDisabledReason: "providerCard.reason.inUse",
    });
    expect(menu.textContent).toContain("common.delete");
    expect(menu.textContent).toContain("providerCard.reason.inUse");
    expect(menu.querySelector('[data-pool-unassign="true"]')).toBeNull();
  });

  it("判据与后端一模一样：只认 `pool-` 前缀，不多认也不少认", () => {
    // 判据两边各写一遍（这里是 `types/pool.ts`，那边是 `model.rs` 的 `looks_projected`）：
    // 前端多认一个字符，别人的行就会被画上「收回」；少认一个，池的行会被画成「删除」。
    // 权威判据仍是 `provider_assignment` 里有没有接线——前缀只用来决定"怎么说话"。
    expect(isPoolRowId(POOL_ROW_ID)).toBe(true);
    expect(isPoolRowId("pool-demo")).toBe(true); // 前缀就是判据，不校验后面的形状
    expect(isPoolRowId("universal-claude-u1")).toBe(false);
    expect(isPoolRowId("my-own-provider")).toBe(false);
    expect(isPoolRowId("Pool-0f2b")).toBe(false); // 大小写不同 = 不是我们的 id
  });
});
