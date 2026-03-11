import { BrowserRouter } from "react-router-dom";
import Navigator from "./routes/routes";

const App = () => {
  return (
    <BrowserRouter>
      <Navigator />
    </BrowserRouter>
  );
};

export default App;
