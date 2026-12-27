# Rebuild

![The Rebuild tool](pictures/rebuild.png)

**What it is for:** models that Repair can't fix. Rebuild wraps a new closed surface around the model and copies its colors.

## Steps

1. Choose **Rebuild**.
2. Set **Smallest detail to keep**. A smaller size follows the model more closely, but gives more triangles and takes longer. The panel says about how many triangles it will give.
3. If the model has several parts, choose the parts to rebuild. The others stay as they are.
4. Press **Rebuild**. Use **Compare** to switch between before and after.

## Good to know

- Details smaller than the size you chose become softer or disappear, such as thin walls and small text.
- A rebuild gives a model that is always closed, so the mesh check says **Ready to print**.

## When something goes wrong

- **This would give far too many triangles:** choose a larger detail size.
- **Nothing would be left of one of the parts:** that part is a flat sheet, or thinner than the detail size. Choose a smaller size, or leave that part out.
