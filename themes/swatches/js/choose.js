// "Choose for me". It picks one of the colours. The page needs none of this.
const box = document.querySelector('.pick');
const strips = [...document.querySelectorAll('.fan li')];
let last = -1;
box.hidden = false;
box.querySelector('button').addEventListener('click', () => {
  let next;
  do next = Math.floor(Math.random() * strips.length); while (next === last);
  last = next;
  strips.forEach((strip, i) => strip.classList.toggle('chosen', i === next));
  box.querySelector('span').textContent = strips[next].querySelector('.chip b').textContent;
});
