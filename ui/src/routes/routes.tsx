import { Navigate, Route, Routes } from "react-router-dom";
import Overview from "@/pages/overview/overview";
import Conversation from "@/pages/conversation/conversation";

const Navigator = () => {
  return (
    <Routes>
      <Route path="/" element={<Navigate to="/overview" />} />
      <Route path="/overview" element={<Overview />} />
      <Route path="/conversation/:id" element={<Conversation />} />
    </Routes>
  );
};

export default Navigator;
